"""Привязывает дома из обращений к справочнику домов и управляющих компаний.

    python scripts/match_houses.py --appeals data/raw/appeals.parquet \\
        --houses data/reference/houses.csv --out data/derived/appeal_houses.csv

На выходе по одной строке на дом из обращений: код муниципалитета, адрес как в обращениях,
найденный дом справочника, ИНН и название УК, качество совпадения.
"""
import argparse, collections, csv, os, sys

import pandas as pd
import pyarrow.parquet as pq

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from core.address import (house_fits, norm_house, norm_street, split_appeal_address, split_registry_address, street_key,
                          street_type, territory_of)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--appeals", required=True)
    ap.add_argument("--houses", default="data/reference/houses.csv")
    ap.add_argument("--out", default="data/derived/appeal_houses.csv")
    a = ap.parse_args()

    ref = list(csv.DictReader(open(a.houses, encoding="utf-8")))
    by_typed, by_street, by_key = collections.defaultdict(list), collections.defaultdict(list), collections.defaultdict(list)
    for r in ref:
        area, settlement, street, house = split_registry_address(r["address"])
        r["_terr"], r["_settlement"], r["_house"] = territory_of(area, settlement), settlement, norm_house(house)
        r["_type"] = street_type(street)
        if not r["_terr"] or r["_house"] is None:
            continue
        by_typed[(r["_terr"], norm_street(street), street_type(street))].append(r)
        by_street[(r["_terr"], norm_street(street))].append(r)
        by_key[(r["_terr"], street_key(street))].append(r)

    ap_df = pq.read_table(a.appeals, columns=["municipality", "agency", "address"]).to_pandas()
    ap_df = ap_df[ap_df.address.str.contains(r"д\. ?\d", na=False)]
    ap_df["mun"] = ap_df.municipality.str.strip()
    names = ap_df[(ap_df.mun != "") & (ap_df.agency.str.strip() != "")].groupby("mun").agency.agg(lambda s: s.value_counts().index[0])
    counts = ap_df.groupby(["mun", "address"]).size()

    rows, stat = [], collections.Counter()
    for (mun, addr), n in counts.items():
        terr = (names.get(mun, "") or "").split(" ")[0]
        street, house = split_appeal_address(addr)
        h = norm_house(house)
        res = {"municipality": mun, "address": addr, "appeals": int(n), "houseguid": "", "registry_address": "",
               "uk_inn": "", "uk_name": "", "match": "нет"}
        if h and terr:
            st, tp = norm_street(street), street_type(street)
            # тип улицы важен: «пл. Победы» и «пр-кт Победы» — разные адреса. Без типа («ул.») ищем по названию.
            cands = by_typed.get((terr, st, tp)) or (by_street.get((terr, st)) if tp == "улица" else None)
            if not cands:
                cands = [c for c in by_key.get((terr, street_key(street)), []) if tp == "улица" or c["_type"] == tp]
            fits = [(c, house_fits(h, c["_house"])) for c in cands]
            exact = [c for c, f in fits if f == "точное"]
            ranged = [c for c, f in fits if f == "диапазон"]
            pick, quality = None, "нет"
            for found, label in ((exact, "точное"), (ranged, "по диапазону")):
                if not found:
                    continue
                if len({c["houseguid"] for c in found}) == 1:
                    pick, quality = found[0], label
                elif len({c["uk_inn"] for c in found}) == 1:
                    pick, quality = found[0], label + ", УК одна"
                else:
                    quality = "неоднозначно"
                break
            res["match"] = quality
            if pick:
                res.update(houseguid=pick["houseguid"], registry_address=pick["address"], uk_inn=pick["uk_inn"], uk_name=pick["uk_name"])
        stat[res["match"]] += 1
        rows.append(res)

    os.makedirs(os.path.dirname(a.out) or ".", exist_ok=True)
    with open(a.out, "w", encoding="utf-8", newline="") as fo:
        w = csv.DictWriter(fo, fieldnames=list(rows[0].keys()), lineterminator="\n")
        w.writeheader(); w.writerows(rows)
    total, total_ap = len(rows), sum(r["appeals"] for r in rows)
    found = [r for r in rows if r["uk_inn"]]
    print("домов в обращениях:", total, "| с найденной УК:", len(found), f"({len(found)/total:.0%})")
    print("обращений на этих домах:", total_ap, "| с найденной УК:", sum(r["appeals"] for r in found), f"({sum(r['appeals'] for r in found)/total_ap:.0%})")
    print(dict(stat))


if __name__ == "__main__":
    main()
