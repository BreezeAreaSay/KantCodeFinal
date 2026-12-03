"""Порядок объезда точек на день: ближайший сосед, затем улучшение перестановками (2-opt).

Расстояния — по прямой. Для 5–10 выездов в день этого достаточно; дорогу по этому порядку рисует карта.
"""
from math import asin, cos, radians, sin, sqrt


def km(a, b) -> float:
    lat1, lon1, lat2, lon2 = map(radians, (a[0], a[1], b[0], b[1]))
    h = sin((lat2 - lat1) / 2) ** 2 + cos(lat1) * cos(lat2) * sin((lon2 - lon1) / 2) ** 2
    return 2 * 6371 * asin(sqrt(h))


def _length(start, pts, order) -> float:
    total, cur = 0.0, start
    for i in order:
        total += km(cur, pts[i])
        cur = pts[i]
    return total + km(cur, start)


def best_order(start, pts) -> dict:
    """start и pts — пары (широта, долгота). Возвращает порядок индексов и длину круга от старта и обратно."""
    if not pts:
        return {"order": [], "km": 0.0}
    left, order, cur = set(range(len(pts))), [], start
    while left:
        nxt = min(left, key=lambda i: km(cur, pts[i]))
        order.append(nxt); left.remove(nxt); cur = pts[nxt]
    improved = True
    while improved:
        improved = False
        for i in range(len(order) - 1):
            for j in range(i + 1, len(order)):
                cand = order[:i] + order[i:j + 1][::-1] + order[j + 1:]
                if _length(start, pts, cand) + 1e-9 < _length(start, pts, order):
                    order, improved = cand, True
    return {"order": order, "km": round(_length(start, pts, order), 1)}
