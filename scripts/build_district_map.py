"""Контуры округов Калининградской области для карты в кабинете администратора.

Берёт границы 22 муниципальных и городских округов из OpenStreetMap (Nominatim, упрощение ~300 м),
переводит в плоские координаты и пишет готовые пути SVG в crates/web/src/district_shapes.rs.
Интерфейс рисует их без внешних запросов. Запускать из корня проекта, нужен интернет:

    python3 scripts/build_district_map.py [--cache /tmp/bounds.json]

С --cache скачанные границы сохраняются в файл и при повторном запуске берутся из него.
Коды — первые пять знаков ОКТМО, как в crates/server/src/management.rs.
"""
import argparse
import json
import math
import os
import time
import urllib.parse
import urllib.request

# код ОКТМО, название в OpenStreetMap, тип округа
DISTRICTS = [
    ("27701", "Калининград", "городской округ"),
    ("27503", "Багратионовский", "муниципальный округ"),
    ("27705", "Балтийский", "городской округ"),
    ("27506", "Гвардейский", "муниципальный округ"),
    ("27507", "Гурьевский", "муниципальный округ"),
    ("27709", "Гусевский", "городской округ"),
    ("27510", "Зеленоградский", "муниципальный округ"),
    ("27513", "Краснознаменский", "муниципальный округ"),
    ("27711", "Ладушкинский", "городской округ"),
    ("27712", "Мамоновский", "городской округ"),
    ("27514", "Неманский", "муниципальный округ"),
    ("27515", "Нестеровский", "муниципальный округ"),
    ("27516", "Озёрский", "муниципальный округ"),
    ("27717", "Пионерский", "городской округ"),
    ("27518", "Полесский", "муниципальный округ"),
    ("27519", "Правдинский", "муниципальный округ"),
    ("27725", "Светловский", "городской округ"),
    ("27734", "Светлогорский", "городской округ"),
    ("27527", "Славский", "муниципальный округ"),
    ("27730", "Советский", "городской округ"),
    ("27539", "Черняховский", "муниципальный округ"),
    ("27740", "Янтарный", "городской округ"),
]
WIDTH = 760  # ширина карты в единицах viewBox; высота — по пропорциям области
LABEL_MIN_KM2 = 600  # подписи прямо на карте — только у крупных округов, остальные видны при наведении


def fetch(name, kind):
    query = "городской округ Калининград" if name == "Калининград" else f"{name} {kind}, Калининградская область"
    url = "https://nominatim.openstreetmap.org/search?" + urllib.parse.urlencode({
        "q": query, "format": "jsonv2", "polygon_geojson": 1, "polygon_threshold": 0.003, "limit": 5, "countrycodes": "ru"})
    request = urllib.request.Request(url, headers={"User-Agent": "inspector-district-map/1.0"})
    with urllib.request.urlopen(request, timeout=60) as response:
        found = json.load(response)
    time.sleep(1.1)  # правила Nominatim: не чаще запроса в секунду
    for item in found:
        if item.get("osm_type") == "relation" and item.get("type") == "administrative" \
                and item["geojson"]["type"] in ("Polygon", "MultiPolygon"):
            return item["geojson"]
    raise SystemExit(f"Не нашёл границу: {query}")


def area_km2(ring):
    lat0 = math.radians(sum(y for _, y in ring) / len(ring))
    pts = [(x * 111.32 * math.cos(lat0), y * 110.57) for x, y in ring]
    return abs(sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(pts, pts[1:] + pts[:1]))) / 2


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cache")
    parser.add_argument("--out", default="crates/web/src/district_shapes.rs")
    args = parser.parse_args()
    cached = json.load(open(args.cache)) if args.cache and os.path.exists(args.cache) else {}
    shapes = {}
    for code, name, kind in DISTRICTS:
        shapes[code] = cached.get(code) or fetch(name, kind)
    if args.cache:
        json.dump(shapes, open(args.cache, "w"), ensure_ascii=False)

    lat0 = math.radians(54.7)  # равнопромежуточная проекция с поправкой на широту области

    def project(lon, lat):
        return lon * math.cos(lat0), -lat

    rings = {}
    for code, geometry in shapes.items():
        polygons = [geometry["coordinates"]] if geometry["type"] == "Polygon" else geometry["coordinates"]
        rings[code] = [ring for polygon in polygons for ring in polygon]
    points = [project(*p) for rs in rings.values() for r in rs for p in r]
    min_x, max_x = min(p[0] for p in points), max(p[0] for p in points)
    min_y, max_y = min(p[1] for p in points), max(p[1] for p in points)
    scale = WIDTH / (max_x - min_x)
    height = round((max_y - min_y) * scale)

    def plane(p):
        x, y = project(*p)
        return (x - min_x) * scale, (y - min_y) * scale

    def centroid(ring):
        a = cx = cy = 0.0
        for (x0, y0), (x1, y1) in zip(ring, ring[1:] + ring[:1]):
            c = x0 * y1 - x1 * y0
            a += c
            cx += (x0 + x1) * c
            cy += (y0 + y1) * c
        return (cx / (3 * a), cy / (3 * a)) if a else ring[0]

    lines = []
    for code, name, _ in DISTRICTS:
        flat = [[plane(p) for p in r] for r in rings[code]]
        path = " ".join("M" + " L".join(f"{x:.1f},{y:.1f}" for x, y in r) + "Z" for r in flat)
        outer = max(range(len(flat)), key=lambda i: area_km2(rings[code][i]))
        x, y = centroid(flat[outer])
        km2 = sum(area_km2(r) for r in rings[code])
        label = km2 >= LABEL_MIN_KM2 or code == "27701"
        lines.append(f'    DistrictShape {{ code: "{code}", km2: {km2:.0f}.0, label: {str(label).lower()}, x: {x:.1f}, y: {y:.1f}, path: "{path}" }},')

    with open(args.out, "w") as out:
        out.write(f"""//! Контуры округов Калининградской области для карты администратора.
//! Файл создан scripts/build_district_map.py по границам OpenStreetMap, руками не править.

/// Контур округа в координатах `VIEW_BOX`.
pub struct DistrictShape {{
    /// Первые пять знаков ОКТМО, как в ответе `/api/management/districts`.
    pub code: &'static str,
    /// Площадь по контуру, км²: мелкие округа рисуются поверх крупных, чтобы на них можно было навести.
    pub km2: f32,
    /// Подписывать прямо на карте: у мелких округов подпись видна при наведении.
    pub label: bool,
    /// Точка подписи по горизонтали.
    pub x: f32,
    /// Точка подписи по вертикали.
    pub y: f32,
    /// Путь SVG.
    pub path: &'static str,
}}

pub const VIEW_BOX: (u32, u32) = ({WIDTH}, {height});

pub const SHAPES: [DistrictShape; {len(DISTRICTS)}] = [
{chr(10).join(lines)}
];
""")
    print(f"{args.out}: {len(DISTRICTS)} округов, {WIDTH}×{height}")


if __name__ == "__main__":
    main()
