#!/usr/bin/env python3
"""Снимает образцы ответов работающего сервера для проверки типов пакета crates/dto.

Запуск из корня репозитория:

    python3 tools/api-samples/fetch.py                      # сервер на http://127.0.0.1:8000
    python3 tools/api-samples/fetch.py --base http://host:8000 --out data/derived/api-samples

Делает только GET-запросы и ничего на сервере не меняет. Образцы ложатся в data/derived/api-samples/:
по папке на вид ответа (meta, queue, appeals, houses, ...). В ответах есть тексты обращений и имена
заявителей, поэтому папка не попадает в git; в коммитимые файлы образцы не переносить.

Запросы второй версии (обзор дня, горячие дома, поиск, предложение передачи) скрипт тоже пробует:
пока сервер их не знает, они пропускаются с пометкой «пока нет».

Образцы разбирает тест `cargo test -p inspector-dto --test samples`.
"""
import argparse
import collections
import datetime
import json
import os
import shutil
import sys
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Папки, которые скрипт ведёт сам: перед съёмкой они очищаются, чтобы не оставалось устаревших образцов.
FOLDERS = ("meta", "queue", "appeals", "houses", "houses-search", "companies", "companies-search",
           "deadlines", "visits", "load", "errors", "overview", "houses-hot", "search", "load-suggest")

UK_STATUSES = ("нет запроса", "письмо направлено", "ждём ответ", "ответа нет, срок вышел", "устранено", "не устранено")
CITIZEN_STATUSES = ("нет ответа", "промежуточный ответ", "итоговый ответ")
KALININGRAD = (54.7195, 20.4985)


class Fetcher:
    def __init__(self, base, out):
        self.base, self.out = base.rstrip("/"), out
        self.saved = collections.Counter()
        self.requests = {}
        self.skipped = []

    def get(self, path, params=None):
        """GET-запрос. Возвращает (код ответа, разобранный JSON или None)."""
        query = {k: v for k, v in (params or {}).items() if v is not None}
        url = self.base + path + ("?" + urllib.parse.urlencode(query) if query else "")
        req = urllib.request.Request(url, method="GET", headers={"Accept": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=60) as res:
                status, raw = res.status, res.read()
        except urllib.error.HTTPError as e:
            status, raw = e.code, e.read()
        try:
            return status, json.loads(raw), url
        except ValueError:
            return status, None, url

    def save(self, folder, name, path, params=None, expect=200):
        """Снимает ответ и кладёт его в <папка>/<имя>.json. Возвращает JSON или None, если ответ не тот."""
        status, body, url = self.get(path, params)
        if status != expect or body is None:
            self.skipped.append(f"{folder}/{name}: ответ {status} на {url}")
            return None
        os.makedirs(os.path.join(self.out, folder), exist_ok=True)
        rel = f"{folder}/{name}.json"
        with open(os.path.join(self.out, rel), "w", encoding="utf-8") as f:
            json.dump(body, f, ensure_ascii=False, indent=1)
        self.saved[folder] += 1
        self.requests[rel] = url
        return body


def spread(items, n):
    """n элементов, равномерно взятых из списка."""
    items = list(items)
    if len(items) <= n:
        return items
    step = len(items) / n
    return [items[int(i * step)] for i in range(n)]


def add_unique(target, items, limit=None):
    added = 0
    for x in items:
        if limit is not None and added >= limit:
            break
        if x is not None and x not in target:
            target.append(x)
            added += 1


def main():
    ap = argparse.ArgumentParser(description="Образцы ответов сервера для проверки типов (только GET)")
    ap.add_argument("--base", default=os.environ.get("API_BASE", "http://127.0.0.1:8000"))
    ap.add_argument("--out", default=os.path.join(ROOT, "data", "derived", "api-samples"))
    args = ap.parse_args()

    for folder in FOLDERS:
        shutil.rmtree(os.path.join(args.out, folder), ignore_errors=True)
    f = Fetcher(args.base, args.out)

    # --- справочники ---
    meta = f.save("meta", "meta", "/api/meta")
    if meta is None:
        sys.exit(f"Сервер {args.base} не отвечает на /api/meta: " + "; ".join(f.skipped))
    today = datetime.date.fromisoformat(meta["today"])
    inspectors = [i["id"] for i in meta["inspectors"]]

    # --- очередь: вся, по страницам, по специалистам и с каждым фильтром ---
    f.save("queue", "default", "/api/queue")
    open_items, offset = [], 0
    while True:
        page = f.save("queue", f"limit-200-offset-{offset}", "/api/queue", {"limit": 200, "offset": offset})
        if not page or not page["items"]:
            break
        open_items += page["items"]
        offset += 200
        if offset >= page["total"]:
            break
    by_assignee = collections.Counter(i["assignee"] for i in open_items if i["assignee"] is not None)
    busy = [a for a, _ in by_assignee.most_common()]
    some_inspectors = []
    add_unique(some_inspectors, busy[:3] + busy[-2:] + inspectors[:2])
    for a in some_inspectors:
        f.save("queue", f"assignee-{a}", "/api/queue", {"assignee": a})
    for sev in range(4):
        f.save("queue", f"severity-{sev}", "/api/queue", {"severity": sev, "limit": 30})
    for n, st in enumerate(UK_STATUSES):
        f.save("queue", f"uk-status-{n}", "/api/queue", {"uk_status": st, "limit": 30})
    for n, st in enumerate(CITIZEN_STATUSES):
        f.save("queue", f"citizen-status-{n}", "/api/queue", {"citizen_status": st, "limit": 30})
    territories = [t for t, _ in collections.Counter(i["territory"] for i in open_items if i["territory"]).most_common(2)]
    for n, t in enumerate(territories):
        f.save("queue", f"territory-{n}", "/api/queue", {"territory": t, "limit": 30})
    if some_inspectors:
        f.save("queue", "assignee-severity", "/api/queue", {"assignee": some_inspectors[0], "severity": 3})
    # фильтры второй версии: прежний сервер их просто не замечает
    for flag in ("urgent", "soon", "uk_waiting"):
        f.save("queue", f"flag-{flag}", "/api/queue", {flag: "true", "limit": 30})
        if some_inspectors:
            f.save("queue", f"flag-{flag}-assignee", "/api/queue", {flag: "true", "assignee": some_inspectors[0], "limit": 30})
    f.save("queue", "empty", "/api/queue", {"assignee": 999999})

    # --- сроки и нагрузка ---
    deadlines = {}
    for days in (7, 14, 30):
        deadlines[days] = f.save("deadlines", f"days-{days}", "/api/deadlines", {"days": days})
        for a in some_inspectors[:3]:
            f.save("deadlines", f"days-{days}-assignee-{a}", "/api/deadlines", {"days": days, "assignee": a})
    f.save("deadlines", "default", "/api/deadlines")
    f.save("deadlines", "days-0", "/api/deadlines", {"days": 0})
    f.save("deadlines", "days-30-limit-5", "/api/deadlines", {"days": 30, "limit": 5})
    f.save("load", "load", "/api/load")
    wide = (deadlines.get(30) or {}).get("items") or []
    # у кого есть предписания: их сроки приходят с другим набором полей
    with_prescriptions = [a for a, _ in collections.Counter(
        i.get("assignee") for i in wide if i.get("prescription_id") and i.get("assignee") is not None).most_common(3)]
    for a in with_prescriptions:
        f.save("deadlines", f"days-30-assignee-{a}", "/api/deadlines", {"days": 30, "assignee": a})

    # --- выезды: сегодня, ближайшая неделя и дни, на которые что-то назначено ---
    visit_kinds = ("проверка предписания", "контрольное мероприятие")
    visit_days = []
    add_unique(visit_days, [today + datetime.timedelta(days=n) for n in range(4)])
    add_unique(visit_days, [datetime.date.fromisoformat(d) for d, _ in collections.Counter(
        i["date"] for i in wide if i["kind"] in visit_kinds).most_common(6)])
    visit_days.append(today - datetime.timedelta(days=400))  # заведомо пустой день
    for day in visit_days:
        res = f.save("visits", f"day-{day}", "/api/visits", {"day": day.isoformat()})
        f.save("visits", f"day-{day}-start", "/api/visits",
               {"day": day.isoformat(), "start_lat": KALININGRAD[0], "start_lon": KALININGRAD[1]})
        whose = [i for i, _ in collections.Counter(
            p["inspector"] for p in (res or {}).get("points", []) if p.get("inspector") is not None).most_common(2)]
        for i in whose:
            f.save("visits", f"day-{day}-inspector-{i}", "/api/visits", {"day": day.isoformat(), "inspector": i})
            f.save("visits", f"day-{day}-inspector-{i}-start", "/api/visits",
                   {"day": day.isoformat(), "inspector": i, "start_lat": KALININGRAD[0], "start_lon": KALININGRAD[1]})
    f.save("visits", "today", "/api/visits")
    if some_inspectors:
        f.save("visits", "today-inspector", "/api/visits", {"inspector": some_inspectors[0]})

    # --- поиск домов и компаний ---
    house_queries = ["", "ленина", "мира 1", "нет-такой-улицы"]
    for item in spread([i for i in open_items if i["address"]], 8):
        words = item["address"].replace(",", " ").replace("ул.", " ").replace("д.", " ").split()
        add_unique(house_queries, [" ".join(words[:2]), words[0] if words else None])
    found_houses = []
    for n, q in enumerate(house_queries):
        res = f.save("houses-search", f"q-{n:02d}", "/api/houses", {"search": q})
        found_houses += res or []
    f.save("houses-search", "limit-50", "/api/houses", {"search": "ул", "limit": 50})

    companies_all = f.save("companies-search", "all", "/api/companies", {"search": "", "limit": 50}) or []
    f.save("companies-search", "default", "/api/companies")
    for n, q in enumerate(("ук", "дом", "жэу", "тсж", "39", "нет-такой-компании")):
        res = f.save("companies-search", f"q-{n:02d}", "/api/companies", {"search": q, "limit": 30})
        companies_all += res or []

    # --- карточки обращений: открытые из очереди и закрытые старые, с домом и без ---
    appeal_ids = []
    add_unique(appeal_ids, [i["id"] for i in open_items[:10]])                                # верх очереди
    add_unique(appeal_ids, [i["id"] for i in open_items if i["house_id"] is None], 6)         # без дома
    add_unique(appeal_ids, [i["id"] for i in open_items if i["address"] is None], 3)          # без адреса
    add_unique(appeal_ids, [i["id"] for i in open_items if i["house_id"] and not i["uk"]], 5)  # дом без УК
    add_unique(appeal_ids, [i["id"] for i in open_items if i["uk_status"] != "нет запроса"], 6)
    add_unique(appeal_ids, [i["id"] for i in open_items if i["citizen_status"] != "нет ответа"], 4)
    add_unique(appeal_ids, [i["id"] for i in open_items if i["knm_date"]], 4)
    add_unique(appeal_ids, [i["id"] for i in open_items[-4:]])                                # низ очереди
    add_unique(appeal_ids, [i["id"] for i in spread(open_items, 12)])
    add_unique(appeal_ids, [i["appeal_id"] for i in wide if i.get("appeal_id") and i["kind"] != "ответ заявителю"], 4)
    appeals = {}
    for aid in appeal_ids:
        appeals[aid] = f.save("appeals", str(aid), f"/api/appeals/{aid}")

    # закрытые: номера из лент домов и равномерно по старым номерам
    closed_ids = []
    for a in appeals.values():
        for t in (a or {}).get("house_timeline", []):
            if t["kind"] == "обращение" and t.get("open") is False:
                add_unique(closed_ids, [t.get("appeal_id")])
    closed_ids = spread(closed_ids, 12)
    first_open = min((i["id"] for i in open_items), default=1000)
    add_unique(closed_ids, [1, 2] + [int(first_open * k / 16) for k in range(1, 16)])
    n_closed = 0
    for aid in closed_ids:
        if aid in appeals or n_closed >= 21:
            continue
        appeals[aid] = f.save("appeals", str(aid), f"/api/appeals/{aid}")
        n_closed += appeals[aid] is not None

    # --- карточки домов ---
    house_ids = []
    add_unique(house_ids, [h for h, _ in collections.Counter(i["house_id"] for i in open_items if i["house_id"]).most_common(8)])
    add_unique(house_ids, [i["house_id"] for i in open_items if i["house_id"] and not i["uk"]], 4)
    add_unique(house_ids, [i.get("house_id") for i in wide if i.get("prescription_id")], 5)
    add_unique(house_ids, [a["house"]["id"] for a in appeals.values() if a and a.get("house") and not a["is_open"]], 6)
    add_unique(house_ids, [h["id"] for h in found_houses if not h["uk_name"]], 4)
    add_unique(house_ids, [h["id"] for h in spread(found_houses, 8)])
    add_unique(house_ids, [i["house_id"] for i in spread([i for i in open_items if i["house_id"]], 8)])
    houses = {}
    for hid in house_ids[:38]:
        houses[hid] = f.save("houses", str(hid), f"/api/houses/{hid}")

    # --- карточки компаний: с рейтингом и без ---
    inns = []
    add_unique(inns, [u for u, _ in collections.Counter(i["uk"]["inn"] for i in open_items if i["uk"]).most_common(6)])
    add_unique(inns, [c["inn"] for c in companies_all if c["rating_score"] is not None], 8)
    add_unique(inns, [c["inn"] for c in companies_all if c["rating_score"] is None], 8)
    add_unique(inns, [c["inn"] for c in companies_all if c["houses_count"] is None], 3)
    add_unique(inns, [h["uk"]["inn"] for h in houses.values() if h and h.get("uk")], 4)
    companies = {}
    for inn in inns[:28]:
        companies[inn] = f.save("companies", inn, f"/api/companies/{inn}")
    # ещё дома: самые «жалобные» у компаний
    extra = []
    for c in companies.values():
        add_unique(extra, [h["id"] for h in (c or {}).get("top_houses", [])[:1] if h["id"] not in houses])
    for hid in extra[: max(0, 38 - len(houses))]:
        houses[hid] = f.save("houses", str(hid), f"/api/houses/{hid}")

    # --- ошибки: тело с полем detail ---
    f.save("errors", "appeal-404", "/api/appeals/999999999", expect=404)
    f.save("errors", "house-404", "/api/houses/999999999", expect=404)
    f.save("errors", "company-404", "/api/companies/0000000000", expect=404)

    # --- вторая версия: пока сервер этих запросов не знает, образцов не будет ---
    v2 = [("overview", f"assignee-{a}", "/api/overview", {"assignee": a}) for a in some_inspectors[:3]]
    v2 += [("houses-hot", "default", "/api/houses/hot", None), ("houses-hot", "limit-30", "/api/houses/hot", {"limit": 30}),
           ("load-suggest", "suggest", "/api/load/suggest", None), ("search", "empty", "/api/search", {"q": ""})]
    for n, q in enumerate(house_queries[1:6] + [str(first_open), str(first_open)[:3]]):
        v2.append(("search", f"q-{n:02d}", "/api/search", {"q": q}))
    not_yet = 0
    for folder, name, path, params in v2:
        before = len(f.skipped)
        if f.save(folder, name, path, params) is None:
            not_yet += 1
            del f.skipped[before:]

    with open(os.path.join(args.out, "_requests.json"), "w", encoding="utf-8") as out:
        json.dump(f.requests, out, ensure_ascii=False, indent=1)

    print(f"Образцы в {args.out}:")
    for folder in FOLDERS:
        if f.saved[folder]:
            print(f"  {folder:17} {f.saved[folder]}")
    print(f"  всего             {sum(f.saved.values())}")
    opened = sum(1 for a in appeals.values() if a and a["is_open"])
    closed = sum(1 for a in appeals.values() if a and not a["is_open"])
    no_house = sum(1 for a in appeals.values() if a and not a["house"])
    print(f"Обращения: открытых {opened}, закрытых {closed}, без дома {no_house}")
    rated = sum(1 for c in companies.values() if c and c["rating"])
    print(f"Компании: с рейтингом {rated}, без рейтинга {sum(1 for c in companies.values() if c) - rated}")
    if not_yet:
        print(f"Запросов второй версии пока нет на сервере: {not_yet}")
    for line in f.skipped:
        print("  пропущено:", line)


if __name__ == "__main__":
    main()
