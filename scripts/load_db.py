"""Загружает данные в PostgreSQL: обращения, дома, УК, дела, демо-предписания, и считает очередь.

    python scripts/load_db.py --appeals data/raw/appeals.parquet --registry "data/raw/Жилищный надзор 2026.xlsx"

Перед запуском должны быть готовы data/reference/*.csv, data/derived/appeal_houses.csv и data/demo/prescriptions_demo.csv
(см. data/README.md). Базу создаёт заново: все таблицы пересоздаются.
"""
import argparse, collections, csv, os, re, sys
from datetime import date, timedelta

import pandas as pd
import pyarrow.parquet as pq

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from core import db
from core.address import house_fits, norm_house, norm_street, short_registry_address, split_appeal_address, street_type, territory_of
from core.problems import ProblemTypes
from core.state import recompute

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# темы, которые ведёт жилищный надзор; остальные обращения нужны только для истории дома
MINISTRY_TOPICS = ("Многоквартирные дома", "Содержание многоквартирного дома", "Управляющая компания",
                   "Теплоснабжение", "Горячее водоснабжение", "Плата за ЖКУ")
TABLES = "jobs, prescriptions, cases, events, appeal_state, appeals, inspectors, house_management, houses, companies, meta"


def org_key(name: str) -> str:
    s = (name or "").lower().replace("ё", "е")
    s = re.sub(r"[«»\"'.,]", " ", s)
    s = re.sub(r"\b(ооо|ао|оао|зао|муп|общество с ограниченной ответственностью|управляющая компания|управляющая организация|ук)\b", " ", s)
    return re.sub(r"[^а-яa-z0-9]", "", s)


def org_without_person(s):
    if not isinstance(s, str):
        return None
    t = re.sub(r"^\s*ДЛ\s+", "", s.strip())
    t = re.sub(r"\s+[А-ЯЁ][а-яё]+\s+[А-ЯЁ]\.\s?[А-ЯЁ]\.?\s*$", "", t)
    return re.sub(r"\s+", " ", t).strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--appeals", default=os.path.join(ROOT, "data/raw/appeals.parquet"))
    ap.add_argument("--registry", default=os.path.join(ROOT, "data/raw/Жилищный надзор 2026.xlsx"))
    ap.add_argument("--today", default="2026-11-17", help="«сегодня» прототипа: последний день в датасете")
    a = ap.parse_args()
    today = date.fromisoformat(a.today)
    types = ProblemTypes()
    conn = db.connect(autocommit=False)
    cur = conn.cursor()
    cur.execute(f"drop table if exists {TABLES} cascade")
    cur.execute(open(os.path.join(ROOT, "db/schema.sql"), encoding="utf-8").read())
    cur.execute("insert into meta values ('today', %s)", [today.isoformat()])

    # --- управляющие компании и рейтинг
    rating = {r["inn"]: r for r in csv.DictReader(open(os.path.join(ROOT, "data/reference/uk_rating_2026.csv"), encoding="utf-8"))}
    comps = list(csv.DictReader(open(os.path.join(ROOT, "data/reference/management_companies.csv"), encoding="utf-8")))
    seen = set()
    for c in comps:
        rt = rating.get(c["inn"], {})
        seen.add(c["inn"])
        cur.execute("insert into companies values (%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)", [
            c["inn"], c["ogrn"] or None, c["type"], c["name_short"] or c["name_full"], c["name_full"], c["territory"] or None, c["legal_address"] or None,
            c["phone"] or None, c["email"] or None, c["site"] or None, c["dispatcher_phone"] or None, int(c["houses_count"] or 0),
            int(rt["score"]) if rt else None, int(rt["rank"]) if rt else None, "каталог"])
    for inn, rt in rating.items():
        if inn not in seen:
            cur.execute("insert into companies (inn, type, name, rating_score, rating_rank, source) values (%s,'uk',%s,%s,%s,'рейтинг')",
                        [inn, rt["name"], int(rt["score"]), int(rt["rank"])])
    by_name = {}
    for r in cur.execute("select inn, name, name_full from companies").fetchall():
        for n in (r["name"], r["name_full"]):
            if n and org_key(n):
                by_name.setdefault(org_key(n), r["inn"])

    # --- обращения
    df = pq.read_table(a.appeals).to_pandas()
    df["mun"] = df.municipality.str.strip()
    names = df[(df.mun != "") & (df.agency.str.strip() != "")].groupby("mun").agency.agg(lambda s: s.value_counts().index[0]).to_dict()

    # --- дома: все адреса с номером дома из обращений
    cat_path = os.path.join(ROOT, "data/reference/houses_catalog.csv")
    year = {r["houseguid"]: r["year_built"] for r in csv.DictReader(open(cat_path, encoding="utf-8"))} if os.path.exists(cat_path) else {}
    # история управления из реестра лицензий: по ней УК дома определяется на «сегодня» прототипа
    history = collections.defaultdict(list)
    lic_path = os.path.join(ROOT, "data/reference/license_registry.csv")
    if os.path.exists(lic_path):
        for r in csv.DictReader(open(lic_path, encoding="utf-8")):
            history[r["houseguid"]].append(r)
    known_inn = {r["inn"] for r in cur.execute("select inn from companies").fetchall()}
    iso = today.isoformat()

    def uk_today(guid, fallback):
        rs = history.get(guid)
        if not rs:
            return fallback, "каталог" if fallback else ""
        ok = [r for r in rs if (not r["start"] or r["start"] <= iso) and (not r["end"] or r["end"] >= iso) and (not r["excluded"] or r["excluded"] > iso)]
        if ok:
            return max(ok, key=lambda r: r["start"])["uk_inn"], "реестр лицензий"
        return (fallback, "каталог") if fallback else (None, "в реестре лицензий действующей записи нет")
    # сколько домов у каждой организации на «сегодня» прототипа: по всему реестру, а не только по домам из обращений
    managed = collections.Counter()
    for guid in history:
        inn, _ = uk_today(guid, None)
        if inn:
            managed[inn] += 1
    for inn in {r["uk_inn"] for rs in history.values() for r in rs} & known_inn:
        cur.execute("update companies set houses_count = %s where inn = %s", [managed.get(inn, 0), inn])

    # один дом в обращениях пишут по-разному («ул. А.Невского, д. 143», «ул. Александра Невского, д. 137»):
    # всё, что привязалось к одной записи справочника, становится одним домом
    house_id, index = {}, collections.defaultdict(list)
    groups, used = collections.OrderedDict(), set()
    for r in csv.DictReader(open(os.path.join(ROOT, "data/derived/appeal_houses.csv"), encoding="utf-8")):
        key = (r["municipality"], r["houseguid"]) if r["houseguid"] else (r["municipality"], "адрес:" + r["address"])
        groups.setdefault(key, []).append(r)
    for (mun, _), rs in sorted(groups.items(), key=lambda kv: not kv[1][0]["houseguid"]):  # сначала дома из справочника
        rs.sort(key=lambda r: -int(r["appeals"]))
        r = rs[0]
        guid = r["houseguid"]
        address = (short_registry_address(r["registry_address"]) if guid else "") or r["address"]
        if (mun, address) in used:
            address = next((x["address"] for x in rs if (mun, x["address"]) not in used), f"{address} ({guid[:8]})")
        used.add((mun, address))
        aliases = sorted({x["address"] for x in rs} - {address})
        y = year.get(guid) or ""
        terr = names.get(mun, "")
        inn, src = uk_today(guid, r["uk_inn"] or None) if guid else (None, "")
        if inn not in known_inn:
            inn = None
        quality = "точное" if any(x["match"].startswith("точное") for x in rs) else r["match"]
        note = "; ".join(x for x in (src, f"адрес: {quality}" if guid else "") if x) or "нет"
        row = cur.execute(
            """insert into houses (municipality, territory, address, houseguid, registry_address, aliases, uk_inn, uk_match, year_built)
               values (%s,%s,%s,%s,%s,%s,%s,%s,%s) returning id""",
            [mun, terr, address, guid or None, r["registry_address"] or None, aliases or None, inn,
             note, int(y) if y.isdigit() and int(y) > 1700 else None]).fetchone()
        for m in history.get(guid, []) if guid else []:
            cur.execute("insert into house_management (house_id, uk_inn, uk_name, start_date, end_date, excluded_date, exclusion_basis) values (%s,%s,%s,%s,%s,%s,%s)",
                        [row["id"], m["uk_inn"] if m["uk_inn"] in known_inn else None, m["uk_name"], m["start"] or None, m["end"] or None, m["excluded"] or None, m["exclusion_basis"] or None])
        for variant in {x["address"] for x in rs} | {address}:
            house_id[(mun, variant)] = row["id"]
            street, house = split_appeal_address(variant)
            h = norm_house(house)
            if h:
                index[(terr.split(" ")[0], norm_street(street))].append((h, street_type(street), row["id"]))

    cur.executemany("insert into inspectors values (%s, %s, null)", [(i, f"Инспектор {i}") for i in range(1, 21)])

    open_from = date(today.year, 9, 1) if today.month >= 9 else today - timedelta(days=75)
    with cur.copy("copy appeals (id, source, received, subject, subsubject, municipality, house_id, address, applicant, description, answer, problem_code, problem_by, is_open, assignee) from stdin") as cp:
        for i, r in enumerate(df.itertuples(index=False), 1):
            hid = house_id.get((r.mun, r.address))
            received = date.fromisoformat(r.appeal_date)
            answer = (r.answer or "").strip()
            is_open = (not answer) and r.subject in MINISTRY_TOPICS and open_from <= received <= today
            code = types.classify(r.description, r.subsubject)["code"]
            cp.write_row((i, "ПОС", received, r.subject, r.subsubject, r.mun, hid, r.address or None, r.applicant_name,
                          r.description, answer or None, code, "правила", is_open, ((hid or i) % 20) + 1 if is_open else None))
    cur.execute("select setval('appeals_id_seq', (select max(id) from appeals))")

    # --- дела из реестра: без ФИО, инспекторы под номерами
    def find_house(text):
        if not isinstance(text, str):
            return None
        t = text.replace("\n", " ")
        terr = territory_of(t) or "Городской"
        t2 = re.sub(r"калининградск\w+ обл\w*\.?,?|г\.?\s*калининград\w*|калининград\w*", " ", t, flags=re.I)
        m = re.search(r"\d+\s*[а-яА-Я]?(?:\s*[-–/]\s*\d+\s*[а-яА-Я]?)?", t2)
        if not m:
            return None
        h = norm_house(m.group(0))
        words = norm_street(t2[:m.start()]).split()
        stype = street_type(t2[:m.start()])
        for k in range(min(4, len(words)), 0, -1):
            cands = index.get((terr, " ".join(words[-k:])))
            if cands and h:
                hit = [c for c in cands if house_fits(h, c[0])]
                hit = [c for c in hit if c[1] == stype] or hit
                exact = [c for c in hit if c[0] == h]
                pick = exact or hit
                if pick:
                    return pick[0][2]
        return None

    x = pd.read_excel(a.registry, header=None, dtype=str).iloc[2:]
    ins = x[8].fillna("").str.extract(r"^([А-ЯЁ]{3})")[0]
    rank = {k: i for i, k in enumerate(ins.dropna().value_counts().index, 1)}
    n_cases = n_house = n_uk = 0
    for r, who in zip(x.itertuples(index=False), ins):
        d = pd.to_datetime(r[5], errors="coerce")
        org = org_without_person(r[7])
        trig = r[3] if isinstance(r[3], str) else ""
        trigger = "не исполнено предписание" if "предпис" in trig.lower() else "прочее" if re.search(r"лп|фюм", trig.lower()) else "по обращению"
        dec = r[15] if isinstance(r[15], str) else ""
        fine = float(dec) if re.fullmatch(r"\s*\d+(\.\d+)?\s*", dec) else None
        decision = ("штраф" if fine is not None else "прекращено" if re.search(r"прекращ|малознач", dec.lower()) else
                    "предупреждение" if "предупрежд" in dec.lower() else "возврат" if "возвра" in dec.lower() else "решения нет")
        paid = float(r[20]) if isinstance(r[20], str) and re.fullmatch(r"\s*\d+(\.\d+)?\s*", r[20]) else None
        hid = find_house(r[4])
        inn = by_name.get(org_key(org or ""))
        n_cases += 1; n_house += bool(hid); n_uk += bool(inn)
        cur.execute("insert into cases (case_date, article, org_name, uk_inn, house_id, address, trigger, decision, fine, paid, inspector) values (%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
                    [None if pd.isna(d) else d.date(), r[6] if isinstance(r[6], str) else None, org, inn, hid,
                     r[4].replace("\n", " ") if isinstance(r[4], str) else None, trigger, decision, fine, paid,
                     rank.get(who) if isinstance(who, str) and rank.get(who, 99) <= 20 else None])

    # --- демо-предписания
    n_pr = 0
    for r in csv.DictReader(open(os.path.join(ROOT, "data/demo/prescriptions_demo.csv"), encoding="utf-8")):
        hid = house_id.get((r["municipality"], r["address"]))
        cur.execute("insert into prescriptions values (%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,true)", [
            r["prescription_id"], r["number"], hid, r["uk_inn"] or None, r["violation_type"], r["requirement"],
            r["issued_date"], r["deadline_date"], r["check_date"] or None, r["status"], int(r["inspector"].split()[-1])])
        n_pr += 1
    conn.commit()
    n_state = recompute(conn, today=today, types=types)
    conn.commit()
    cur.execute("analyze")
    conn.commit()
    c = cur.execute("select (select count(*) from appeals) a, (select count(*) from appeals where is_open) o, (select count(*) from houses) h, (select count(*) from houses where uk_inn is not null) hu, (select count(*) from companies) c").fetchone()
    print(f"обращений {c['a']}, открытых {c['o']}, домов {c['h']} (с УК {c['hu']}), организаций {c['c']}")
    print(f"дел {n_cases}: привязано к дому {n_house}, к организации {n_uk}; предписаний {n_pr}; рассчитано состояний {n_state}")


if __name__ == "__main__":
    main()
