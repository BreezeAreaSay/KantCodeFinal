"""Перераспределение нагрузки: что передать от перегруженных специалистов и кому.

Чистая функция: на вход число открытых обращений у каждого и обращения, которые можно передать, на выход план.
Правило — docs/api.md, раздел «Нагрузка и перераспределение».
"""


def plan(open_now: dict, movable: dict) -> dict:
    """open_now: {специалист: открытых обращений}. movable: {специалист: [обращения, по которым работа не начата,
    уже в порядке передачи]}; у каждого обращения есть id. Возвращает limit, moves, from и after."""
    n, total = len(open_now), sum(open_now.values())
    # ceil(1.15 × среднее) в целых числах: дробное 1.15 даёт ошибку округления на ровных значениях
    limit = -(-115 * total // (100 * n)) if n else 0
    load = dict(open_now)
    over = sorted((i for i in load if load[i] > limit), key=lambda i: (-load[i], i))
    free = [i for i in load if i not in over]
    moves = []
    for src in over if free else []:
        for appeal in movable.get(src, [])[: load[src] - limit]:
            dst = min(free, key=lambda i: (load[i], i))
            load[src] -= 1
            load[dst] += 1
            moves.append({"appeal": appeal, "from": src, "to": dst})
    given = {m["from"] for m in moves}
    return {"limit": limit, "moves": moves, "from": [i for i in over if i in given],
            "after": {"min": min(load.values(), default=0), "max": max(load.values(), default=0)}}
