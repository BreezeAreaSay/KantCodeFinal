"""Находит координаты домов, куда назначены выезды, и записывает их в базу и в файл-кэш.

    python scripts/geocode_houses.py              # дома с действующими предписаниями и назначенными проверками
    python scripts/geocode_houses.py --all-open   # плюс дома всех открытых обращений
    python scripts/geocode_houses.py --retry      # заново спросить о домах, которые раньше не нашлись

Откуда координаты: если задан YANDEX_GEOCODER_KEY (в окружении или в .env) — геокодер Яндекса,
иначе Nominatim (OpenStreetMap): не чаще одного запроса в секунду, запросы по очереди.
В запрос уходит только адрес дома.

Найденное пишется в houses.lat и houses.lon и в data/derived/house_coords.csv. При каждом запуске
кэш сначала применяется к базе, поэтому после пересоздания базы координаты возвращаются без запросов.
Дома, которые не нашлись, запоминаются в data/derived/house_coords_missing.csv, чтобы не спрашивать
о них при каждом запуске.
"""
import argparse, csv, json, os, re, sys, time, urllib.error, urllib.parse, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
from core import db, settings
from core.address import norm_house, norm_street, split_appeal_address, split_registry_address
from core.route import km

CACHE = os.path.join(ROOT, "data/derived/house_coords.csv")
MISSING = os.path.join(ROOT, "data/derived/house_coords_missing.csv")
CACHE_FIELDS = ["municipality", "address", "lat", "lon", "source"]
MISSING_FIELDS = ["municipality", "address", "source", "reason"]

# Калининградская область: всё, что вне этих границ, — ошибка геокодера
LAT_MIN, LAT_MAX, LON_MIN, LON_MAX = 54.2, 55.4, 19.5, 23.0
REGION = "Калининградская область"
USER_AGENT = "inspector-prototype/0.1"
NOMINATIM_URL = "https://nominatim.openstreetmap.org/search"
NOMINATIM_PAUSE = 1.1   # секунд между запросами: правила Nominatim — не чаще одного в секунду
YANDEX_URL = "https://geocode-maps.yandex.ru/v1/"
YANDEX_PAUSE = 0.2
SAME_PLACE_KM = 0.3     # ответы дальше друг от друга — это разные дома с одинаковым адресом

VISIT_HOUSES = """
    select house_id from prescriptions where status in ('действует', 'срок истёк, проверка не проведена')
    union
    select a.house_id from appeal_state s join appeals a on a.id = s.appeal_id where s.knm_date is not null"""
OPEN_HOUSES = "select house_id from appeals where is_open"

STREET_WORDS = [("ул", "улица"), ("пр-кт|пр-т|просп", "проспект"), ("пер", "переулок"), ("б-р", "бульвар"),
                ("пл", "площадь"), ("наб", "набережная"), ("ш", "шоссе"), ("пр-д", "проезд"), ("туп", "тупик"),
                ("мкр", "микрорайон")]


class Refused(Exception):
    """Сервис отказал (нет доступа или превышен лимит): дальше не спрашиваем."""


class Failed(Exception):
    """Запрос не прошёл (сеть, сбой сервиса): дом не считается ненайденным."""


def full_street(street: str) -> str:
    """«ул. Ю.Гагарина» -> «улица Гагарина»: сокращения раскрываем, инициалы убираем."""
    s = (street or "").strip()
    for pat, word in STREET_WORDS:
        m = re.match(rf"^(?:{pat})\.?\s+(.+)$", s, flags=re.I)
        if m:
            s = f"{word} {m.group(1)}"
            break
    return re.sub(r"\s+", " ", re.sub(r"\b[А-ЯЁ]\.\s*", "", s)).strip()


def house_number(house: str) -> str:
    """«д. 5А, корп. 1» -> «5А к1»."""
    h = re.sub(r"^\s*(?:д|дом)\.?\s*", "", (house or "").strip(), flags=re.I)
    h = re.sub(r"[,\s]+(?:корпус|корп|к)\.?\s*(?=\d)", " к", h, flags=re.I)
    h = re.sub(r"[,\s]+(?:строение|стр)\.?\s*(?=\d)", " с", h, flags=re.I)
    return h.strip()


def settlement_name(part: str) -> str:
    """«г. Гурьевск» -> «Гурьевск», «п. Храброво» -> «Храброво»."""
    return re.sub(r"^(?:г|город|п|пос|поселок|посёлок|с|село|д|дер|пгт|х|ст)\.?\s+", "", (part or "").strip(), flags=re.I)


def queries(house: dict) -> list[dict]:
    """Варианты запроса по дому, от более надёжного к менее надёжному.

    Адрес из реестра содержит населённый пункт, но номер дома там бывает диапазоном («д. 24-26»),
    поэтому вторым вариантом идёт тот же населённый пункт с номером дома из обращений.
    """
    street, number = split_appeal_address(house["address"])
    street, number = full_street(street), house_number(number)
    out = []
    if house["registry_address"]:
        _, settlement, reg_street, reg_house = split_registry_address(house["registry_address"])
        place = settlement_name(settlement)
        if place and reg_house:
            out.append({"place": place, "area": "", "street": full_street(reg_street), "house": house_number(reg_house)})
            if street and number:
                out.append({"place": place, "area": "", "street": street, "house": number})
    if not out and street and number and house["territory"]:
        if "Город Калининград" in house["territory"]:
            out.append({"place": "Калининград", "area": "", "street": street, "house": number})
        else:  # известен только округ: улица с таким названием может быть в нескольких посёлках
            out.append({"place": "", "area": house["territory"], "street": street, "house": number})
    # дом «27-29» на карте бывает записан двумя домами, 27 и 29: последним вариантом спрашиваем первый номер
    for q in list(out):
        m = re.match(r"^(\d+[А-Яа-яЁё]?)\s*[-–]\s*\d", q["house"])
        if m:
            out.append({**q, "house": m.group(1)})
    seen, uniq = set(), []
    for q in out:
        key = (q["place"], q["area"], q["street"].lower().replace("ё", "е"), q["house"].lower())
        if key not in seen:
            seen.add(key); uniq.append(q)
    return uniq


def query_text(q: dict) -> str:
    return ", ".join(p for p in (REGION, q["area"], q["place"], q["street"], q["house"]) if p)


def in_region(lat: float, lon: float) -> bool:
    return LAT_MIN <= lat <= LAT_MAX and LON_MIN <= lon <= LON_MAX


def http_json(url: str, params: dict):
    req = urllib.request.Request(url + "?" + urllib.parse.urlencode(params), headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            return json.load(resp)
    except urllib.error.HTTPError as e:
        if e.code in (401, 403, 429):
            raise Refused(f"сервис ответил {e.code}") from e
        raise Failed(f"сервис ответил {e.code}") from e
    except (urllib.error.URLError, TimeoutError, ValueError) as e:
        raise Failed(str(e)) from e


def same_house(asked: str, got: str) -> bool:
    """Тот ли дом вернул геокодер: «24» подходит к «24-26», «4А» не подходит к «4»."""
    a, b = norm_house(asked), norm_house(got)
    if not a or not b:
        return False
    if a[0] == a[1] and b[0] == b[1]:
        return a == b
    if a[0] > b[1] or b[0] > a[1]:
        return False
    for single, rng in ((a, b), (b, a)):  # в диапазоне «29-37» только нечётные номера
        if single[0] == single[1] and rng[0] % 2 == rng[1] % 2 and single[0] % 2 != rng[0] % 2:
            return False
    return True


def has_words(words: str, text: str) -> bool:
    text = text.lower().replace("ё", "е")
    return all(re.search(rf"(?<![а-яa-z0-9]){re.escape(w)}(?![а-яa-z0-9])", text) for w in words.lower().replace("ё", "е").split())


def same_street(asked: str, road: str, full_name: str) -> bool:
    """«улица Разина» и «улица Степана Разина» — одна улица: слова одного названия целиком входят в другое."""
    a = set(norm_street(asked).split())
    if not a:
        return False
    if not road:  # у дома на карте улица не указана: ищем название в полном адресе
        return has_words(" ".join(a), full_name)
    b = set(norm_street(road).split())
    return bool(b) and (a <= b or b <= a)


def ask_nominatim(q: dict):
    """Возвращает ((широта, долгота), None) или (None, причина)."""
    params = {"format": "jsonv2", "countrycodes": "ru", "addressdetails": 1, "limit": 5, "accept-language": "ru",
              "viewbox": f"{LON_MIN},{LAT_MAX},{LON_MAX},{LAT_MIN}", "bounded": 1}
    if q["place"]:
        params.update(street=f'{q["house"]} {q["street"]}', city=q["place"])
    else:
        params["q"] = f'{q["street"]} {q["house"]}, {q["area"]}'
    good, outside = [], False
    where = q["place"] or q["area"].split()[0]
    for r in http_json(NOMINATIM_URL, params):
        name, addr = r.get("display_name") or "", r.get("address") or {}
        if not (same_house(q["house"], addr.get("house_number") or "") and same_street(q["street"], addr.get("road") or "", name)
                and has_words(where, name)):
            continue
        lat, lon = float(r["lat"]), float(r["lon"])
        if in_region(lat, lon):
            good.append((lat, lon))
        else:
            outside = True
    if not good:
        return None, "точка вне Калининградской области" if outside else "такого дома нет на карте OpenStreetMap"
    if any(km(good[0], g) > SAME_PLACE_KM for g in good[1:]):
        return None, "нашлось несколько домов с таким адресом в разных местах"
    return good[0], None


def ask_yandex(q: dict, key: str):
    """Возвращает ((широта, долгота), None) или (None, причина). Подходит только точный ответ «дом»."""
    data = http_json(YANDEX_URL, {"apikey": key, "geocode": query_text(q), "format": "json", "lang": "ru_RU", "results": 1})
    try:
        members = data["response"]["GeoObjectCollection"]["featureMember"]
    except (KeyError, TypeError) as e:
        raise Failed("непонятный ответ геокодера Яндекса") from e
    for m in members:
        obj = m.get("GeoObject") or {}
        info = (obj.get("metaDataProperty") or {}).get("GeocoderMetaData") or {}
        if info.get("kind") != "house" or info.get("precision") != "exact":
            continue
        lon, lat = map(float, obj["Point"]["pos"].split())  # у Яндекса сначала долгота
        if in_region(lat, lon):
            return (lat, lon), None
        return None, "точка вне Калининградской области"
    return None, "Яндекс не нашёл точно такой дом"


def read_csv(path: str) -> list[dict]:
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def write_csv(path: str, fields: list[str], rows: list[dict]) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=fields)
        w.writeheader()
        w.writerows(rows)


def append_cache(row: dict) -> None:
    """Дописывает строку сразу: если запуск прервётся, найденное не пропадёт."""
    os.makedirs(os.path.dirname(CACHE), exist_ok=True)
    new = not os.path.exists(CACHE)
    with open(CACHE, "a", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=CACHE_FIELDS)
        if new:
            w.writeheader()
        w.writerow(row)


def apply_cache(conn) -> int:
    """Переносит координаты из файла-кэша в базу. Возвращает, сколько домов обновлено."""
    n = 0
    for r in read_csv(CACHE):
        try:
            lat, lon = float(r["lat"]), float(r["lon"])
        except (KeyError, TypeError, ValueError):
            continue
        n += conn.execute("""update houses set lat = %s, lon = %s where municipality = %s and (address = %s or %s = any(aliases))
                             and (lat is distinct from %s or lon is distinct from %s)""",
                          [lat, lon, r["municipality"], r["address"], r["address"], lat, lon]).rowcount
    return n


def label(house: dict) -> str:
    """Адрес для отчёта: с населённым пунктом, если он известен."""
    qs = queries(house)
    where = (qs[0]["place"] or qs[0]["area"]) if qs else house["territory"]
    return f'{where}, {house["address"]}' if where else house["address"]


def main():
    ap = argparse.ArgumentParser(description="Координаты домов для экрана «Выезды»")
    ap.add_argument("--all-open", action="store_true", help="добавить дома всех открытых обращений")
    ap.add_argument("--retry", action="store_true", help="заново спросить о домах, которые раньше не нашлись")
    a = ap.parse_args()

    settings.load_env()
    key = settings.get("YANDEX_GEOCODER_KEY")
    source, pause = ("yandex", YANDEX_PAUSE) if key else ("nominatim", NOMINATIM_PAUSE)
    conn = db.connect(autocommit=True)

    restored = apply_cache(conn)
    wanted = VISIT_HOUSES + (" union " + OPEN_HOUSES if a.all_open else "")
    houses = conn.execute(f"""select id, municipality, territory, address, registry_address, lat, lon from houses
                              where id in ({wanted}) order by territory, address""").fetchall()
    todo = [h for h in houses if h["lat"] is None or h["lon"] is None]
    print(f"Домов нужно: {len(houses)}. Из кэша восстановлено: {restored}. Без координат: {len(todo)}. Источник: {source}.")

    # о ком уже спрашивали у этого же источника и не нашли
    missing = {(r["municipality"], r["address"]): r for r in read_csv(MISSING)}
    not_found, failed, found_now, last, errors, refused = [], [], 0, 0.0, 0, None
    try:
        for i, h in enumerate(todo, 1):
            hk = (h["municipality"], h["address"])
            known = missing.get(hk)
            if known and known["source"] == source and not a.retry:
                not_found.append((h, known["reason"] + " (проверено раньше)"))
                continue
            qs = queries(h)
            if not qs:
                not_found.append((h, "неизвестен населённый пункт"))
                continue
            if refused:
                failed.append((h, refused))
                continue
            point, reason = None, ""
            try:
                for q in qs:
                    wait = last + pause - time.monotonic()
                    if wait > 0:
                        time.sleep(wait)
                    try:
                        point, reason = ask_yandex(q, key) if key else ask_nominatim(q)
                    finally:
                        last = time.monotonic()
                    if point:
                        break
                errors = 0
            except Refused as e:
                refused = f"запросы остановлены: {e}"
                failed.append((h, refused))
                continue
            except Failed as e:
                errors += 1
                failed.append((h, f"запрос не прошёл: {e}"))
                if errors >= 3:
                    refused = "запросы остановлены: три сбоя подряд"
                continue
            if point:
                lat, lon = round(point[0], 6), round(point[1], 6)
                conn.execute("update houses set lat = %s, lon = %s where id = %s", [lat, lon, h["id"]])
                append_cache({"municipality": h["municipality"], "address": h["address"], "lat": lat, "lon": lon, "source": source})
                missing.pop(hk, None)
                found_now += 1
            else:
                missing[hk] = {"municipality": h["municipality"], "address": h["address"], "source": source, "reason": reason}
                not_found.append((h, reason))
            print(f"  {i}/{len(todo)} {label(h)}: {'найден' if point else reason}", flush=True)
    finally:
        if missing or os.path.exists(MISSING):
            write_csv(MISSING, MISSING_FIELDS, list(missing.values()))

    have = len(houses) - len(todo) + found_now
    print(f"\nДомов нужно было: {len(houses)}")
    print(f"Координаты есть: {have} (найдено сейчас: {found_now}, было в базе и кэше: {len(houses) - len(todo)})")
    print(f"Не найдено: {len(not_found)}")
    for h, reason in not_found:
        print(f"  {label(h)} — {reason}")
    if failed:
        print(f"Не удалось спросить: {len(failed)} (запустите скрипт ещё раз)")
        for h, reason in failed:
            print(f"  {label(h)} — {reason}")


if __name__ == "__main__":
    main()
