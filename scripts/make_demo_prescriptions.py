"""Делает ДЕМО-набор предписаний со сроками: настоящих у нас нет, колонки сроков в реестре пустые.

    python scripts/make_demo_prescriptions.py --appeals data/raw/appeals.parquet \\
        --appeal-houses data/derived/appeal_houses.csv --out data/demo/prescriptions_demo.csv

Адреса и названия УК настоящие, сами предписания выдуманы. В каждой строке is_demo=1,
номера начинаются с «ДЕМО». Набор воспроизводим: при том же --seed получается тот же файл.

Что в наборе:
- «повтор»: дома, по которым сейчас есть открытое обращение на ту же тему, что и предписание.
  На них проверяется подсказка «по дому уже есть предписание по такому же нарушению»;
- остальные: дома с несколькими обращениями за год, предписания во всех состояниях.
"""
import argparse, csv, os, random
from datetime import date, timedelta

import pandas as pd
import pyarrow.parquet as pq

# подтема обращения -> (что требуется устранить, обычный срок предписания в днях)
VIOLATIONS = {
    "Кровля": ("Устранить протечки кровли, восстановить кровельное покрытие", 30),
    "Отопление": ("Восстановить работу системы отопления, обеспечить нормативную температуру в помещениях", 10),
    "Подвалы и чердаки": ("Устранить подтопление подвала, очистить и просушить подвальное помещение", 30),
    "Уборка": ("Обеспечить уборку мест общего пользования по утверждённому графику", 14),
    "Лифт": ("Восстановить работоспособность лифта", 10),
    "Стены и фасады": ("Устранить разрушение отделочного слоя фасада, выполнить ремонт", 60),
    "Места общего пользования": ("Выполнить ремонт мест общего пользования", 45),
    "Водоснабжение": ("Восстановить подачу воды с нормативными параметрами", 10),
    "Внутридомовые коммуникации": ("Устранить течь трубопровода, восстановить работу инженерных сетей", 14),
    "Ремонт подъезда": ("Выполнить текущий ремонт подъезда", 60),
    "Освещение": ("Восстановить освещение в местах общего пользования", 14),
    "Электрооборудование": ("Привести электрооборудование в исправное состояние", 14),
    "Вентиляция": ("Восстановить работу вентиляции", 21),
    "Засор общедомовых систем": ("Устранить засор общедомовой системы канализации", 7),
    "Жалоба на кровлю и водосток": ("Устранить протечки кровли, восстановить водосток", 30),
    "Жалоба на работу лифта": ("Восстановить работоспособность лифта", 10),
    "Жалоба на содержание подвала": ("Устранить подтопление подвала, очистить подвальное помещение", 30),
    "Жалоба на уборку подъезда и лифтов": ("Обеспечить уборку подъезда и лифтов по графику", 14),
    "Жалоба на тепло дома": ("Обеспечить нормативную температуру в помещениях дома", 10),
}
TOPICS = ["Многоквартирные дома", "Содержание многоквартирного дома", "Теплоснабжение"]


def workday(d: date) -> date:
    while d.weekday() >= 5:
        d += timedelta(days=1)
    return d


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--appeals", required=True)
    ap.add_argument("--appeal-houses", default="", help="результат match_houses.py: из него берётся УК дома")
    ap.add_argument("--out", default="data/demo/prescriptions_demo.csv")
    ap.add_argument("--today", default="2026-11-17", help="«сегодня» демо: последний день в датасете")
    ap.add_argument("--n", type=int, default=120)
    ap.add_argument("--repeat", type=int, default=30, help="сколько предписаний сделать под открытые обращения")
    ap.add_argument("--seed", type=int, default=42)
    a = ap.parse_args()
    rnd = random.Random(a.seed)
    today = date.fromisoformat(a.today)

    df = pq.read_table(a.appeals, columns=["subject", "subsubject", "municipality", "agency", "address", "appeal_date", "answer"]).to_pandas()
    df = df[df.subject.isin(TOPICS) & df.subsubject.isin(VIOLATIONS) & df.address.str.contains(r"д\. ?\d", na=False)].copy()
    df["d"] = pd.to_datetime(df.appeal_date).dt.date
    df["mun"] = df.municipality.str.strip()

    uk = {}
    if a.appeal_houses and os.path.exists(a.appeal_houses):
        for r in csv.DictReader(open(a.appeal_houses, encoding="utf-8")):
            if r["uk_inn"]:
                uk[(r["municipality"], r["address"])] = (r["uk_inn"], r["uk_name"])

    rows, used = [], set()

    def add(mun, agency, addr, topic, appeal_day, kind):
        text, term = VIOLATIONS[topic]
        if kind == "повтор":
            # предписание выдано до открытого обращения и ещё не закрыто
            issued = workday(appeal_day - timedelta(days=rnd.randint(12, 45)))
            deadline = workday(max(issued + timedelta(days=term), today + timedelta(days=rnd.randint(-8, 25))))
        else:
            issued = workday(appeal_day + timedelta(days=rnd.randint(25, 50)))
            deadline = workday(issued + timedelta(days=term))
        if issued >= today:
            return
        knm = workday(issued - timedelta(days=rnd.randint(0, 3)))
        check, status = "", ""
        if deadline > today:
            status = "действует"
            check = workday(deadline + timedelta(days=rnd.randint(1, 5)))
        elif kind == "повтор" or (today - deadline).days <= 20 and rnd.random() < 0.7:
            status = "срок истёк, проверка не проведена"
            check = workday(today + timedelta(days=rnd.randint(1, 7)))
        else:
            status = rnd.choices(["исполнено", "не исполнено"], weights=[65, 35])[0]
            check = workday(deadline + timedelta(days=rnd.randint(1, 10)))
            if check > today:
                status, check = "срок истёк, проверка не проведена", workday(today + timedelta(days=rnd.randint(1, 7)))
        inn, name = uk.get((mun, addr), ("", ""))
        n = len(rows) + 1
        rows.append({
            "prescription_id": f"ДЕМО-{n:04d}", "number": f"ДЕМО-ЖК/{issued.year}-{n:04d}",
            "municipality": mun, "territory": agency, "address": addr, "uk_inn": inn, "uk_name": name,
            "violation_type": topic, "requirement": text,
            "basis_appeal_date": appeal_day.isoformat(), "knm_date": knm.isoformat(),
            "issued_date": issued.isoformat(), "deadline_date": deadline.isoformat(),
            "status": status, "check_date": check.isoformat() if check else "",
            "inspector": f"Инспектор {rnd.randint(1, 20)}", "scenario": kind, "is_demo": 1,
        })
        used.add((mun, addr, topic))

    # 1. под открытые обращения: тема предписания совпадает с темой открытого обращения
    opened = df[(df.answer.str.strip() == "") & (df.d >= today - timedelta(days=45))]
    opened = opened.sort_values(["d", "address"]).drop_duplicates(["mun", "address", "subsubject"])
    for r in opened.sample(n=min(a.repeat, len(opened)), random_state=a.seed).itertuples():
        add(r.mun, r.agency, r.address, r.subsubject, r.d, "повтор")

    # 2. остальные: дома с несколькими обращениями за последний год
    year = df[(df.d >= today - timedelta(days=365)) & (df.d <= today - timedelta(days=30)) & (df.answer.str.strip() != "")]
    grp = year.groupby(["mun", "agency", "address", "subsubject"]).agg(n=("d", "size"), last=("d", "max")).reset_index()
    grp = grp[grp.n >= 2].sort_values(["n", "address"], ascending=[False, True])
    pool = [r for r in grp.itertuples() if (r.mun, r.address, r.subsubject) not in used]
    rnd.shuffle(pool)
    for r in pool:
        if len(rows) >= a.n:
            break
        add(r.mun, r.agency, r.address, r.subsubject, r.last, "обычное")

    # выезды на «сегодня»: шесть проверок предписаний в Калининграде у одного инспектора
    today_rows = [r for r in rows if r["municipality"] == "27701000" and r["status"] in ("действует", "срок истёк, проверка не проведена")]
    rnd.shuffle(today_rows)
    for r in today_rows[:6]:
        r["status"], r["check_date"], r["inspector"] = "срок истёк, проверка не проведена", today.isoformat(), "Инспектор 1"
        if r["deadline_date"] >= today.isoformat():
            r["deadline_date"] = workday(today - timedelta(days=rnd.randint(2, 6))).isoformat()

    os.makedirs(os.path.dirname(a.out) or ".", exist_ok=True)
    with open(a.out, "w", encoding="utf-8", newline="") as fo:
        w = csv.DictWriter(fo, fieldnames=list(rows[0].keys()), lineterminator="\n")
        w.writeheader(); w.writerows(rows)
    st = pd.Series([r["status"] for r in rows]).value_counts().to_dict()
    print("предписаний:", len(rows), "| под открытые обращения:", sum(r["scenario"] == "повтор" for r in rows),
          "| с известной УК:", sum(bool(r["uk_inn"]) for r in rows))
    print(st)


if __name__ == "__main__":
    main()
