"""Скачивает из открытого каталога dominfo.ru сведения об УК и ТСЖ Калининградской области и их домах.

    python scripts/fetch_uk_registry.py --raw data/raw/dominfo

Каталог берёт данные из ГИС ЖКХ. Список организаций — из его карты сайта (ИНН начинается с 39).
Между запросами пауза; при шести ошибках подряд скрипт останавливается. Повторный запуск докачивает недостающее.
"""
import argparse, json, os, re, time, urllib.request

BASE = "https://dominfo.ru"
UA = "Mozilla/5.0 (X11; Linux x86_64)"


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read().decode("utf-8")


def post(path, body, tries=3):
    data = json.dumps(body).encode()
    for k in range(tries):
        try:
            req = urllib.request.Request(BASE + path, data=data, headers={
                "User-Agent": UA, "Content-Type": "application/json", "Accept": "application/json"})
            with urllib.request.urlopen(req, timeout=40) as r:
                return json.loads(r.read().decode("utf-8"))
        except Exception as e:  # noqa: BLE001
            err = e
            time.sleep(3 * (k + 1))
    raise err


def region_slugs(prefix):
    slugs = []
    index = get(BASE + "/api_uk_companies_index-sitemap.xml")
    for i in range(len(re.findall(r"<sitemap>", index))):
        xml = get(f"{BASE}/api_uk_companies__{i}-sitemap.xml")
        slugs += re.findall(r"<loc>[^<]*/uk/([^<]*-" + prefix + r"\d{8})</loc>", xml)
    return sorted(set(slugs))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    ap.add_argument("--inn-prefix", default="39", help="код региона в ИНН, 39 — Калининградская область")
    ap.add_argument("--pause", type=float, default=0.4)
    a = ap.parse_args()
    os.makedirs(a.raw, exist_ok=True)
    slugs = region_slugs(a.inn_prefix)
    print("организаций в карте сайта:", len(slugs), flush=True)
    fails = 0
    for i, slug in enumerate(slugs):
        f = os.path.join(a.raw, slug + ".json")
        if os.path.exists(f):
            continue
        try:
            c = post("/api/management/company/get", {"link": slug})["response"]["data"]["company"]
            time.sleep(a.pause)
            houses, off = [], 0
            while True:
                r = post("/api/houses/house/GetListByCompanyId", {
                    "company_id": c["common"]["id"], "order_by": "year", "sort": "desc", "count": 1000, "offset": off,
                })["response"]["data"]
                part = r.get("houses") or []
                houses += part
                off += len(part)
                if not part or off >= (r.get("all") or 0):
                    break
                time.sleep(a.pause)
            json.dump({"company": c, "houses": houses}, open(f, "w", encoding="utf-8"), ensure_ascii=False)
            fails = 0
        except Exception as e:  # noqa: BLE001
            fails += 1
            print("ошибка", slug, repr(e)[:150], flush=True)
            if fails >= 6:
                print("стоп: шесть ошибок подряд", flush=True)
                break
        if i % 25 == 0:
            print(f"{i + 1}/{len(slugs)}", flush=True)
        time.sleep(a.pause)


if __name__ == "__main__":
    main()
