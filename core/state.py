"""Пересчёт состояния открытых обращений: приоритет, причины, статусы двух дорожек (заявитель и УК).

Вызывается после каждого действия инспектора (для одного обращения) и раз в сутки (для всех открытых):
«осталось дней» меняется каждый день, даже если ничего не происходило.
"""
import json
from datetime import date

from .priority import score
from .problems import ProblemTypes

ACTIVE_PRESCRIPTION = ("действует", "срок истёк, проверка не проведена")


def today_of(conn) -> date:
    row = conn.execute("select value from meta where key = 'today'").fetchone()
    return date.fromisoformat(row["value"]) if row else date.today()


def recompute(conn, appeal_ids=None, today: date = None, types: ProblemTypes = None) -> int:
    types = types or ProblemTypes()
    today = today or today_of(conn)
    where, params = "a.is_open", []
    if appeal_ids is not None:
        where, params = "a.id = any(%s)", [list(appeal_ids)]
    rows = conn.execute(
        f"""select a.id, a.received, a.subsubject, a.problem_code, a.house_id, a.applicant, c.rating_score
            from appeals a left join houses h on h.id = a.house_id left join companies c on c.inn = h.uk_inn
            where {where}""", params).fetchall()
    if not rows:
        return 0
    ids = [r["id"] for r in rows]
    house_ids = sorted({r["house_id"] for r in rows if r["house_id"]})

    others = {r["id"]: r["n"] for r in conn.execute(
        """select a.id, count(distinct o.applicant) filter (where o.applicant is distinct from a.applicant) as n
           from appeals a join appeals o on o.house_id = a.house_id and o.received between %s::date - 90 and %s::date
           where a.id = any(%s) group by a.id""", [today, today, ids])}
    repeat = {r["id"] for r in conn.execute(
        """select a.id from appeals a where a.id = any(%s) and a.applicant is not null and exists (
               select 1 from appeals o where o.house_id = a.house_id and o.applicant = a.applicant
                 and o.id <> a.id and o.received <= a.received)""", [ids])}
    presc = {}
    for p in conn.execute(
            "select house_id, violation_type, deadline_date from prescriptions where house_id = any(%s) and status = any(%s) order by deadline_date",
            [house_ids, list(ACTIVE_PRESCRIPTION)]):
        presc.setdefault(p["house_id"], []).append(p)
    events = {}
    for e in conn.execute("select appeal_id, type, payload, due_date, event_date from events where appeal_id = any(%s) order by id", [ids]):
        events.setdefault(e["appeal_id"], []).append(e)

    out = []
    for r in rows:
        ev = events.get(r["id"], [])
        uk_status, uk_due, citizen_status, knm_date, manual = "нет запроса", None, "нет ответа", None, 0
        for e in ev:
            p = e["payload"] or {}
            if e["type"] == "uk_request_sent":
                uk_status, uk_due = "ждём ответ", e["due_date"]
            elif e["type"] == "uk_letter_sent":
                if uk_status == "нет запроса":
                    uk_status = "письмо направлено"
            elif e["type"] == "uk_answered":
                uk_status, uk_due = ("устранено" if p.get("fixed") else "не устранено"), None
            elif e["type"] == "citizen_answered":
                citizen_status = "итоговый ответ" if p.get("final") else "промежуточный ответ"
            elif e["type"] == "knm_planned":
                knm_date = date.fromisoformat(p["date"]) if p.get("date") else None
            elif e["type"] == "priority_adjusted":
                manual += int(p.get("delta") or 0)
        if uk_status == "ждём ответ" and uk_due and uk_due < today:
            uk_status = "ответа нет, срок вышел"
        pr = None
        plist = presc.get(r["house_id"]) or []
        if plist:
            same = [p for p in plist if p["violation_type"] == r["subsubject"]]
            p = (same or plist)[0]
            pr = {"same": bool(same), "deadline": p["deadline_date"].isoformat()}
        problem = types.describe(r["problem_code"], r["subsubject"] or "")
        s = score(problem, r["received"], today, {
            "other_applicants": others.get(r["id"], 0), "repeat_applicant": r["id"] in repeat,
            "prescription": pr, "uk_rating": r["rating_score"], "manual": manual}, types)
        out.append((r["id"], today, s["score"], s["severity"], s["days_left"], json.dumps(s["reasons"], ensure_ascii=False),
                    uk_status, citizen_status, uk_due, knm_date))
    with conn.cursor() as cur:
        cur.executemany(
            """insert into appeal_state (appeal_id, as_of, score, severity, days_left, reasons, uk_status, citizen_status, uk_due, knm_date)
               values (%s, %s, %s, %s, %s, %s::jsonb, %s, %s, %s, %s)
               on conflict (appeal_id) do update set as_of = excluded.as_of, score = excluded.score, severity = excluded.severity,
                 days_left = excluded.days_left, reasons = excluded.reasons, uk_status = excluded.uk_status,
                 citizen_status = excluded.citizen_status, uk_due = excluded.uk_due, knm_date = excluded.knm_date""", out)
    return len(out)
