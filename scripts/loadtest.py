"""Нагрузочная проверка: раздувает базу до миллиона обращений и измеряет время ответа сервера.

    createdb inspector_load
    DATABASE_URL=postgresql://.../inspector_load python scripts/load_db.py
    DATABASE_URL=postgresql://.../inspector_load python scripts/loadtest.py --total 1000000 --open 5000

Запускать на отдельной базе: скрипт добавляет в неё синтетические копии обращений (source = 'нагрузка').
Копии повторяют настоящие тексты со сдвигом дат в прошлое, поэтому размер строк и индексов реалистичен.
"""
import argparse, math, os, random, resource, statistics, sys, time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from core import db
from core.state import recompute, today_of


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--total", type=int, default=1_000_000)
    ap.add_argument("--open", type=int, default=5000, help="сколько открытых обращений сделать")
    ap.add_argument("--runs", type=int, default=200)
    a = ap.parse_args()
    random.seed(1)
    conn = db.connect(autocommit=True)
    today = today_of(conn)
    base = conn.execute("select count(*) n from appeals where source = 'ПОС'").fetchone()["n"]
    have = conn.execute("select count(*) n from appeals").fetchone()["n"]
    if have < a.total:
        copies = math.ceil((a.total - have) / base)
        t = time.time()
        conn.execute("""
            insert into appeals (source, received, subject, subsubject, municipality, house_id, address, applicant, description, answer, problem_code, problem_by, is_open)
            select 'нагрузка', a.received - (g * 170 + (random() * 60)::int), a.subject, a.subsubject, a.municipality, a.house_id, a.address,
                   a.applicant || ' ' || g, a.description, coalesce(a.answer, 'Ответ направлен.'), a.problem_code, a.problem_by, false
            from appeals a cross join generate_series(1, %s) g where a.source = 'ПОС'""", [copies])
        print(f"добавлено копий: {copies} x {base}, {time.time() - t:.0f} с", flush=True)
    opened = conn.execute("select count(*) n from appeals where is_open").fetchone()["n"]
    if opened < a.open:
        conn.execute("""
            insert into appeals (source, received, subject, subsubject, municipality, house_id, address, applicant, description, problem_code, problem_by, is_open, assignee)
            select 'нагрузка', %s::date - (random() * 32)::int, subject, subsubject, municipality, house_id, address, applicant || ' н', description,
                   problem_code, problem_by, true, (random() * 19)::int + 1
            from appeals where source = 'ПОС' and house_id is not null order by random() limit %s""", [today, a.open - opened])
    conn.execute("analyze")
    t = time.time()
    n = recompute(conn, today=today)
    t_recompute = time.time() - t
    c = conn.execute("select (select count(*) from appeals) total, (select count(*) from appeals where is_open) open, pg_size_pretty(pg_database_size(current_database())) size").fetchone()
    print(f"в базе обращений: {c['total']}, открытых: {c['open']}, размер базы: {c['size']}")
    print(f"суточный пересчёт очереди ({n} обращений): {t_recompute:.1f} с", flush=True)

    from fastapi.testclient import TestClient
    from api.main import app
    ids = [r["id"] for r in conn.execute("select id from appeals where is_open order by random() limit 400")]
    houses = [r["house_id"] for r in conn.execute("select house_id from appeals where is_open and house_id is not null order by random() limit 400")]
    busy = [r["house_id"] for r in conn.execute("select house_id from appeals where house_id is not null group by 1 order by count(*) desc limit 50")]
    inns = [r["uk_inn"] for r in conn.execute("select uk_inn from houses where uk_inn is not null group by 1 order by count(*) desc limit 100")]
    text = "Уже две недели протекает крыша над квартирой 32, в комнате мокрый потолок. Управляющая компания не реагирует."
    created = []
    with TestClient(app) as cl:
        def new():
            r = cl.post("/api/appeals", json={"text": text, "address": "ул. Гайдара, д. 90"})
            created.append(r.json()["id"]); return r
        tests = [
            ("Очередь, первая страница", lambda: cl.get("/api/queue", params={"limit": 50})),
            ("Очередь одного инспектора", lambda: cl.get("/api/queue", params={"limit": 50, "assignee": random.randint(1, 20)})),
            ("Очередь, страница 20", lambda: cl.get("/api/queue", params={"limit": 50, "offset": 1000})),
            ("Карточка обращения", lambda: cl.get(f"/api/appeals/{random.choice(ids)}")),
            ("Карточка дома", lambda: cl.get(f"/api/houses/{random.choice(houses)}")),
            ("Карточка дома из 50 самых «шумных»", lambda: cl.get(f"/api/houses/{random.choice(busy)}")),
            ("Карточка УК", lambda: cl.get(f"/api/companies/{random.choice(inns)}")),
            ("Сроки на 14 дней", lambda: cl.get("/api/deadlines", params={"days": 14, "assignee": random.randint(1, 20)})),
            ("Черновик запроса в УК", lambda: cl.post(f"/api/appeals/{random.choice(ids)}/draft", json={"kind": "uk_request"})),
            ("Новое обращение: в очередь с приоритетом", new),
        ]
        print(f"\n{'запрос':42s} {'медиана':>9s} {'95%':>9s} {'худший':>9s}  (мс, {a.runs} вызовов)")
        for name, fn in tests:
            runs = a.runs if "Новое" not in name else 50
            fn()
            ts = []
            for _ in range(runs):
                t = time.perf_counter(); r = fn(); ts.append((time.perf_counter() - t) * 1000)
                assert r.status_code == 200, (name, r.status_code, r.text[:200])
            ts.sort()
            print(f"{name:42s} {statistics.median(ts):9.1f} {ts[int(len(ts) * 0.95) - 1]:9.1f} {ts[-1]:9.1f}", flush=True)
    conn.execute("delete from appeals where id = any(%s)", [created])
    print(f"\nпамять процесса сервера: {resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024:.0f} МБ")


if __name__ == "__main__":
    main()
