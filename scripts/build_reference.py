"""Собирает справочники УК и домов Калининградской области из сырых ответов каталога dominfo.ru.

    python scripts/build_reference.py --raw <каталог с json> --out data/reference

Сырые файлы получает scripts/fetch_uk_registry.py. ФИО руководителей и учредителей в справочник не попадают.
"""
import argparse, csv, glob, json, os


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    ap.add_argument("--out", default="data/reference")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    companies, houses = [], []
    for f in sorted(glob.glob(os.path.join(a.raw, "*.json"))):
        d = json.load(open(f, encoding="utf-8"))
        c = d["company"]
        cm, reg = c.get("common", {}), c.get("region", {})
        name = cm.get("name") or {}
        lic = c.get("licence") or {}
        disp = c.get("dispatcher") or {}
        geo = ((c.get("legal_info") or {}).get("address") or {})
        companies.append({
            "inn": cm.get("inn"), "ogrn": cm.get("ogrn"), "type": cm.get("type"),
            "name_short": " ".join((name.get("short") or "").split()),
            "name_full": " ".join((name.get("full") or "").split()),
            "name_clean": name.get("clean"),
            "territory": reg.get("name"), "territory_type": reg.get("cat_name"),
            "legal_address": cm.get("legal_address"), "actual_address": cm.get("actual_address"),
            "phone": cm.get("phone"), "email": (cm.get("email") or "").strip().lower(), "site": cm.get("site"),
            "dispatcher_phone": disp.get("phone"),
            "houses_count": len(d["houses"]), "area_m2": cm.get("areas"),
            "licence_number": lic.get("number"),
            "lat": geo.get("geo_lat"), "lon": geo.get("geo_lon"),
            "source_url": "https://dominfo.ru/uk/" + (cm.get("link") or ""),
        })
        for h in d["houses"]:
            houses.append({
                "houseguid": h.get("houseguid"), "address": h.get("address"),
                "year_built": h.get("year"), "area_m2": h.get("area"),
                "management_basis": h.get("basis"),
                "uk_inn": cm.get("inn"), "uk_name": " ".join((name.get("short") or "").split()),
                "source_url": "https://dominfo.ru/dom/" + (h.get("link") or ""),
            })
    for fn, rows in (("management_companies.csv", companies), ("houses_catalog.csv", houses)):
        with open(os.path.join(a.out, fn), "w", encoding="utf-8", newline="") as fo:
            w = csv.DictWriter(fo, fieldnames=list(rows[0].keys()), lineterminator="\n")
            w.writeheader(); w.writerows(rows)
    print("компаний:", len(companies), "| домов:", len(houses),
          "| с почтой:", sum(1 for c in companies if c["email"]),
          "| без домов:", sum(1 for c in companies if not c["houses_count"]))


if __name__ == "__main__":
    main()
