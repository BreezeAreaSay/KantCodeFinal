"""Превращает выгрузку «Реестр лицензий субъекта РФ» из ГИС ЖКХ в справочники проекта.

    python scripts/import_license_registry.py --xlsx "data/raw/Реестр лицензий субъекта РФ 39 на 03.12.2026 20-15-00.xlsx"

Пишет в data/reference:
- license_registry.csv — все записи «лицензиат — дом» с датами: по ним видно, кто управлял домом в любой день;
- houses.csv — по одной строке на дом с управляющей организацией на дату выгрузки.
  Дома ТСЖ и ЖСК в реестре лицензий не значатся: для них берётся запись из каталога (houses_catalog.csv);
- management_companies.csv — дополняется лицензиатами, которых не было в каталоге.
"""
import argparse, csv, os, re
from datetime import date, datetime

import pandas as pd

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def d(s):
    try:
        return datetime.strptime(str(s).strip()[:10], "%d.%m.%Y").date()
    except (ValueError, TypeError):
        return None


def short_name(full: str) -> str:
    s = re.sub(r"\s+", " ", full or "").strip()
    s = re.sub(r"ОБЩЕСТВО С ОГРАНИЧЕННОЙ ОТВЕТСТВЕННОСТЬЮ", "ООО", s, flags=re.I)
    s = re.sub(r"(МУНИЦИПАЛЬНОЕ|ГОСУДАРСТВЕННОЕ) УНИТАРНОЕ ПРЕДПРИЯТИЕ", lambda m: "МУП" if m.group(1).upper().startswith("М") else "ГУП", s, flags=re.I)
    s = re.sub(r"АКЦИОНЕРНОЕ ОБЩЕСТВО", "АО", s, flags=re.I)
    s = re.sub(r"УПРАВЛЯЮЩАЯ КОМПАНИЯ", "УК", s, flags=re.I)
    return s


def current(rows, on: date):
    """Действующая на дату запись: полномочия начались и не закончились, дом не исключён."""
    ok = [r for r in rows if (r["start"] is None or r["start"] <= on)
          and (r["end"] is None or r["end"] >= on) and (r["excluded"] is None or r["excluded"] > on)]
    return max(ok, key=lambda r: r["start"] or date.min) if ok else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--xlsx", required=True)
    ap.add_argument("--out", default=os.path.join(ROOT, "data/reference"))
    a = ap.parse_args()
    m = re.search(r"на (\d{2}\.\d{2}\.\d{4})", os.path.basename(a.xlsx))
    snapshot = d(m.group(1)) if m else date.today()
    df = pd.read_excel(a.xlsx, header=5, dtype=str)
    df.columns = [str(c).strip() for c in df.columns]
    c = list(df.columns)
    rows = []
    for r in df.itertuples(index=False):
        if not isinstance(r[13], str) or not isinstance(r[14], str):
            continue
        rows.append({
            "houseguid": r[14].strip(), "address": re.sub(r"\s+", " ", r[13]).strip(),
            "uk_inn": (r[11] or "").strip(), "uk_name": short_name(r[10]), "uk_name_full": re.sub(r"\s+", " ", r[10] or "").strip(),
            "ogrn": (r[12] or "").strip() if isinstance(r[12], str) else "",
            "licence_number": r[1], "licence_status": r[3],
            "start": d(r[16]) or d(r[15]), "end": d(r[17]), "excluded": d(r[18]),
            "exclusion_basis": r[19].strip() if isinstance(r[19], str) else "",
        })
    fields = ["houseguid", "address", "uk_inn", "uk_name", "licence_number", "licence_status", "start", "end", "excluded", "exclusion_basis"]
    with open(os.path.join(a.out, "license_registry.csv"), "w", encoding="utf-8", newline="") as fo:
        w = csv.DictWriter(fo, fieldnames=fields, lineterminator="\n", extrasaction="ignore")
        w.writeheader()
        for r in sorted(rows, key=lambda r: (r["address"], r["start"] or date.min)):
            w.writerow({k: (v.isoformat() if isinstance(v, date) else (v or "")) for k, v in r.items()})

    by_house = {}
    for r in rows:
        by_house.setdefault(r["houseguid"], []).append(r)
    houses, n_cur = [], 0
    for guid, rs in by_house.items():
        cur = current(rs, snapshot)
        n_cur += bool(cur)
        houses.append({"houseguid": guid, "address": max(rs, key=lambda r: r["start"] or date.min)["address"],
                       "uk_inn": cur["uk_inn"] if cur else "", "uk_name": cur["uk_name"] if cur else "",
                       "since": cur["start"].isoformat() if cur and cur["start"] else "",
                       "source": "реестр лицензий ГИС ЖКХ" if cur else "реестр лицензий ГИС ЖКХ: действующей записи нет",
                       "records": len(rs)})
    # ТСЖ и ЖСК в реестре лицензий не значатся: если действующей записи нет, берём организацию из каталога
    cat_path = os.path.join(a.out, "houses_catalog.csv")
    comp_path = os.path.join(a.out, "management_companies.csv")
    comps = list(csv.DictReader(open(comp_path, encoding="utf-8")))
    tsg = {x["inn"] for x in comps if x["type"] == "tsg"}
    n_tsg = 0
    if os.path.exists(cat_path):
        cat = {r["houseguid"]: r for r in csv.DictReader(open(cat_path, encoding="utf-8")) if r["uk_inn"] in tsg}
        for h in houses:
            r = cat.pop(h["houseguid"], None)
            if r and not h["uk_inn"]:
                h.update(uk_inn=r["uk_inn"], uk_name=r["uk_name"], source="каталог dominfo.ru (ТСЖ, ЖСК)"); n_tsg += 1
        for guid, r in cat.items():
            if guid not in by_house:
                n_tsg += 1
                houses.append({"houseguid": guid, "address": r["address"], "uk_inn": r["uk_inn"], "uk_name": r["uk_name"],
                               "since": "", "source": "каталог dominfo.ru (ТСЖ, ЖСК)", "records": 1})
    with open(os.path.join(a.out, "houses.csv"), "w", encoding="utf-8", newline="") as fo:
        w = csv.DictWriter(fo, fieldnames=list(houses[0].keys()), lineterminator="\n")
        w.writeheader(); w.writerows(houses)

    have = {x["inn"] for x in comps}
    added = 0
    for r in rows:
        if r["uk_inn"] and r["uk_inn"] not in have:
            have.add(r["uk_inn"]); added += 1
            row = {k: "" for k in comps[0].keys()}
            row.update(inn=r["uk_inn"], ogrn=r["ogrn"], type="uk", name_short=r["uk_name"], name_full=r["uk_name_full"],
                       licence_number=r["licence_number"], houses_count="0", source_url="https://dom.gosuslugi.ru/#!/rls-public/licenses")
            comps.append(row)
    cnt = {}
    for h in houses:
        if h["uk_inn"]:
            cnt[h["uk_inn"]] = cnt.get(h["uk_inn"], 0) + 1
    for x in comps:
        x["houses_count"] = cnt.get(x["inn"], 0)
    with open(comp_path, "w", encoding="utf-8", newline="") as fo:
        w = csv.DictWriter(fo, fieldnames=list(comps[0].keys()), lineterminator="\n")
        w.writeheader(); w.writerows(comps)
    print(f"дата выгрузки: {snapshot}; записей «лицензиат — дом»: {len(rows)}; домов: {len(by_house)}, с действующей УК: {n_cur}")
    print(f"домов ТСЖ и ЖСК из каталога: {n_tsg}; всего домов в справочнике: {len(houses)}; новых организаций: {added}; всего организаций: {len(comps)}")


if __name__ == "__main__":
    main()
