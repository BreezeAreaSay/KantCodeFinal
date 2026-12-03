"""Сервер помощника инспектора. Запуск: uvicorn api.main:app --port 8000

Сервер не хранит состояния между запросами: всё лежит в базе, поэтому его можно запускать в нескольких копиях.
Описание запросов с примерами — docs/api.md, интерактивная версия — /docs.
"""
import json
import os
import re
from contextlib import asynccontextmanager
from datetime import date, timedelta
from typing import Any, Optional

from fastapi import FastAPI, HTTPException, Query
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse
from fastapi.staticfiles import StaticFiles
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel

from core import db, settings

settings.load_env()

from core.address import house_fits, norm_house, norm_street, split_appeal_address, street_type
from core.anonymize import extract_apartment, scrub
from core.letters import CITIZEN_KINDS, add_workdays, citizen_answer, info_letter, uk_request
from core.problems import ProblemTypes
from core.route import best_order
from core.state import recompute, today_of

types = ProblemTypes()
pool = ConnectionPool(db.url(), kwargs={"row_factory": dict_row}, min_size=1, max_size=10, open=False)


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open()
    yield
    pool.close()


app = FastAPI(title="Помощник жилищного инспектора", version="0.1", lifespan=lifespan)
app.add_middleware(CORSMiddleware, allow_origins=["*"], allow_methods=["*"], allow_headers=["*"])

EVENT_TYPES = {
    "uk_request_sent": "Запрос в УК отправлен",
    "uk_letter_sent": "В УК направлено информационное письмо",
    "uk_answered": "УК ответила",
    "citizen_answered": "Ответ заявителю отправлен",
    "knm_planned": "Назначено контрольное мероприятие",
    "priority_adjusted": "Приоритет изменён вручную",
    "problem_changed": "Тип проблемы изменён",
    "assigned": "Передано другому специалисту",
    "closed": "Обращение закрыто",
    "reopened": "Обращение возвращено в работу",
}


def problem_label(code, subsubject):
    return types.by_code[code]["label"] if code in types.by_code else (subsubject or "Иное")


def short(text, n=220):
    text = " ".join((text or "").split())
    return text if len(text) <= n else text[: n - 1].rstrip() + "…"


def queue_row(r):
    return {
        "id": r["id"], "received": r["received"], "source": r["source"], "address": r["address"], "house_id": r["house_id"],
        "territory": r["territory"], "topic": r["subsubject"], "text": short(r["description"], 180),
        "problem": {"code": r["problem_code"], "label": problem_label(r["problem_code"], r["subsubject"])},
        "score": r["score"], "severity": r["severity"], "severity_label": types.severity_labels[r["severity"]],
        "days_left": r["days_left"], "reply_due": r["received"] + timedelta(days=types.cfg["reply_days"]),
        "reasons": r["reasons"], "uk_status": r["uk_status"], "citizen_status": r["citizen_status"],
        "uk_due": r["uk_due"], "knm_date": r["knm_date"], "assignee": r["assignee"],
        "uk": {"inn": r["uk_inn"], "name": r["uk_name"]} if r["uk_inn"] else None,
    }


QUEUE_SQL = """
select a.id, a.received, a.source, a.subsubject, a.address, a.house_id, a.assignee, a.problem_code,
       left(a.description, 400) as description, h.territory, h.uk_inn, c.name as uk_name,
       s.score, s.severity, s.days_left, s.reasons, s.uk_status, s.citizen_status, s.uk_due, s.knm_date
from appeal_state s
join appeals a on a.id = s.appeal_id
left join houses h on h.id = a.house_id
left join companies c on c.inn = h.uk_inn
"""


def queue_counts(conn, assignee=None):
    """Счётчики над очередью: по всем специалистам или по одному."""
    flt, p = (" and a.assignee = %s", [assignee]) if assignee else ("", [])
    return conn.execute(
        f"""select count(*) as open,
                   count(*) filter (where s.days_left < 0) as reply_overdue,
                   count(*) filter (where s.days_left between 0 and 5) as reply_soon,
                   count(*) filter (where s.severity >= 2) as urgent,
                   count(*) filter (where s.uk_status = 'ответа нет, срок вышел') as uk_overdue
            from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open{flt}""", p).fetchone()


def month_series(conn, today, sql, params):
    """Обращения по месяцам за два года, включая месяцы без обращений. sql отдаёт пары (первый день месяца, число)."""
    first = date(today.year - 2 + (today.month == 12), today.month % 12 + 1, 1)
    got = {r["m"]: r["n"] for r in conn.execute(sql, [first, today] + params)}
    out, y, m = [], first.year, first.month
    while (y, m) <= (today.year, today.month):
        out.append({"month": f"{y}-{m:02d}", "n": got.get(date(y, m, 1), 0)})
        y, m = (y + 1, 1) if m == 12 else (y, m + 1)
    return out


def rating_of(conn, score, rank):
    if score is None:
        return None
    total = conn.execute("select count(*) n from companies where rating_rank is not null").fetchone()["n"]
    return {"score": score, "rank": rank, "of": total, "source": "мониторинг Народного фронта и министерства, 30.06.2026"}


GREETING = re.compile(r"Уважаем(ый|ая)(\s+[А-ЯЁ][а-яё]+){1,3}\s*[!,.]?\s*")


@app.get("/api/meta", summary="Сегодняшняя дата прототипа, счётчики, справочники")
def meta():
    with pool.connection() as conn:
        today = today_of(conn)
        c = queue_counts(conn)
        inspectors = conn.execute("select id, name from inspectors order by id").fetchall()
    return {"today": today, "counts": c, "inspectors": inspectors, "severity_labels": types.severity_labels,
            "problem_types": [{"code": t["code"], "label": t["label"], "severity": t["severity"], "norm_days": t.get("norm_days"),
                               "norm_verified": bool(t.get("norm_verified"))} for t in types.types],
            "event_types": EVENT_TYPES, "citizen_answer_kinds": CITIZEN_KINDS,
            "map": {"yandex_key": settings.get("YANDEX_MAPS_JS_KEY") or None,
                    "start": {"lat": settings.get_float("START_LAT"), "lon": settings.get_float("START_LON")}}}


@app.get("/api/queue", summary="Очередь открытых обращений по приоритету")
def queue(assignee: Optional[int] = None, territory: Optional[str] = None, severity: Optional[int] = None,
          uk_status: Optional[str] = None, citizen_status: Optional[str] = None,
          limit: int = Query(50, le=200), offset: int = 0):
    where, params = ["a.is_open"], []
    for cond, val in (("a.assignee = %s", assignee), ("h.territory = %s", territory), ("s.severity = %s", severity),
                      ("s.uk_status = %s", uk_status), ("s.citizen_status = %s", citizen_status)):
        if val is not None:
            where.append(cond); params.append(val)
    w = " where " + " and ".join(where)
    with pool.connection() as conn:
        total = conn.execute("select count(*) n from appeal_state s join appeals a on a.id = s.appeal_id left join houses h on h.id = a.house_id" + w, params).fetchone()["n"]
        rows = conn.execute(QUEUE_SQL + w + " order by s.score desc, a.received, a.id limit %s offset %s", params + [limit, offset]).fetchall()
        counts = queue_counts(conn, assignee)
    return {"total": total, "counts": counts, "items": [queue_row(r) for r in rows]}


def house_timeline(conn, house_id, limit=40, exclude_appeal=None):
    """Лента дома: обращения, действия, дела и предписания одним списком, от новых к старым."""
    if not house_id:
        return []
    items = []
    for r in conn.execute("select id, received, subsubject, description, answer, applicant, is_open from appeals where house_id = %s order by received desc, id desc limit %s", [house_id, limit]):
        if r["id"] == exclude_appeal:
            continue
        items.append({"date": r["received"], "kind": "обращение", "appeal_id": r["id"], "title": r["subsubject"],
                      "text": short(r["description"]), "open": r["is_open"],
                      # в ответах встречается обращение по имени и отчеству: в ленте дома оно не нужно
                      "answer": short(GREETING.sub("", r["answer"]), 260) if r["answer"] else None})
    for r in conn.execute("select e.event_date, e.type, e.payload, e.appeal_id from events e where e.house_id = %s and e.appeal_id is distinct from %s order by e.id desc limit %s",
                          [house_id, exclude_appeal, limit]):
        items.append({"date": r["event_date"], "kind": "действие", "appeal_id": r["appeal_id"], "title": EVENT_TYPES.get(r["type"], r["type"]),
                      "text": short((r["payload"] or {}).get("note") or (r["payload"] or {}).get("body") or "")})
    for r in conn.execute("select case_date, article, org_name, trigger, decision, fine from cases where house_id = %s order by case_date desc", [house_id]):
        text = f"{r['org_name'] or ''}; повод: {r['trigger']}; итог: {r['decision']}" + (f", {int(r['fine'])} ₽" if r["fine"] else "")
        items.append({"date": r["case_date"], "kind": "дело", "title": f"Дело об административном правонарушении, {r['article'] or ''}".strip(", "), "text": text})
    for r in conn.execute("select id, issued_date, deadline_date, status, violation_type, requirement, is_demo from prescriptions where house_id = %s order by issued_date desc", [house_id]):
        items.append({"date": r["issued_date"], "kind": "предписание", "title": f"Предписание {r['id']}: {r['violation_type']}",
                      "text": f"{r['requirement']}. Срок до {r['deadline_date'].strftime('%d.%m.%Y')}, статус: {r['status']}", "demo": r["is_demo"]})
    items.sort(key=lambda x: (x["date"] or date.min), reverse=True)
    return items[:limit]


def house_timeline_total(conn, house_id):
    return conn.execute("""select (select count(*) from appeals where house_id = %(h)s) + (select count(*) from events where house_id = %(h)s)
                                  + (select count(*) from cases where house_id = %(h)s) + (select count(*) from prescriptions where house_id = %(h)s) as n""",
                        {"h": house_id}).fetchone()["n"]


def house_summary(conn, house_id, today):
    if not house_id:
        return None
    h = conn.execute("""select h.*, c.name as uk_name, c.email as uk_email, c.phone as uk_phone, c.rating_score, c.rating_rank
                        from houses h left join companies c on c.inn = h.uk_inn where h.id = %s""", [house_id]).fetchone()
    if not h:
        return None
    st = conn.execute("""select count(*) filter (where received >= %s::date - 90) as appeals_90d,
                                count(distinct applicant) filter (where received >= %s::date - 90) as applicants_90d,
                                count(*) as appeals_total, min(received) as first_appeal
                         from appeals where house_id = %s""", [today, today, house_id]).fetchone()
    topics = conn.execute("select subsubject as topic, count(*) n from appeals where house_id = %s and received >= %s::date - 90 group by 1 order by 2 desc limit 5", [house_id, today]).fetchall()
    pres = conn.execute("select id, violation_type, requirement, issued_date, deadline_date, check_date, status, is_demo from prescriptions where house_id = %s and status in ('действует', 'срок истёк, проверка не проведена') order by deadline_date", [house_id]).fetchall()
    # прототип живёт в своём «сегодня»: записи реестра с более поздними датами ещё не случились
    history = conn.execute(
        """select uk_inn, uk_name, start_date,
                  case when end_date <= %(t)s then end_date end as end_date,
                  case when excluded_date <= %(t)s then excluded_date end as excluded_date,
                  case when excluded_date <= %(t)s then exclusion_basis end as exclusion_basis
           from house_management where house_id = %(h)s and (start_date is null or start_date <= %(t)s)
           order by start_date desc nulls last""", {"h": house_id, "t": today}).fetchall()
    return {"id": h["id"], "address": h["address"], "territory": h["territory"], "year_built": h["year_built"],
            "lat": h["lat"], "lon": h["lon"], "registry_address": h["registry_address"], "aliases": h["aliases"] or [],
            "uk": {"inn": h["uk_inn"], "name": h["uk_name"], "email": h["uk_email"], "phone": h["uk_phone"],
                   "rating_score": h["rating_score"], "rating_rank": h["rating_rank"],
                   "source": h["uk_match"]} if h["uk_inn"] else None,
            "uk_note": h["uk_match"],
            "management_history": history,
            "stats": {**st, "topics_90d": topics}, "active_prescriptions": pres}


def appeal_detail(conn, appeal_id):
    a = conn.execute("select * from appeals where id = %s", [appeal_id]).fetchone()
    if not a:
        raise HTTPException(404, "Обращение не найдено")
    today = today_of(conn)
    s = conn.execute("select * from appeal_state where appeal_id = %s", [appeal_id]).fetchone()
    problem = types.describe(a["problem_code"], a["subsubject"] or "")
    house = house_summary(conn, a["house_id"], today)
    events = conn.execute("select id, type, payload, author, event_date, due_date from events where appeal_id = %s order by id", [appeal_id]).fetchall()
    hints = []
    if house:
        same = [p for p in house["active_prescriptions"] if p["violation_type"] == a["subsubject"]]
        if same:
            p = same[0]
            hints.append({"code": "prescription_same", "text": f"По дому действует предписание по такому же нарушению, срок до {p['deadline_date'].strftime('%d.%m.%Y')}. Заявителю можно сообщить срок предписания и дату проверки.",
                          "suggest": {"draft": "citizen_answer", "citizen_kind": "prescription_active"}})
        others = (house["stats"]["applicants_90d"] or 0) - 1
        if others > 0:
            hints.append({"code": "others", "text": f"За 90 дней на дом жаловались ещё {others} чел. Посмотрите историю дома: возможно, это одна проблема."})
        if not house["uk"]:
            hints.append({"code": "no_uk", "text": "Управляющая компания дома в справочнике не найдена: выберите её вручную."})
    if problem.get("norm_days") is not None and not problem.get("norm_verified"):
        hints.append({"code": "norm_unverified", "text": "Нормативный срок для этого типа проблемы записан предварительно и требует сверки с документом."})
    return {
        "id": a["id"], "received": a["received"], "source": a["source"], "subject": a["subject"], "topic": a["subsubject"],
        "address": a["address"], "apartment": a["apartment"], "applicant": a["applicant"],
        "description": a["description"], "answer": a["answer"], "is_open": a["is_open"], "assignee": a["assignee"],
        "problem": {k: problem[k] for k in ("code", "label", "severity", "norm_days", "norm_text", "norm_verified", "norm_source", "apartment", "matched_by", "matched_fragment")}
                   | {"determined_by": a["problem_by"], "about": a["problem_about"]},
        "state": ({"score": s["score"], "severity": s["severity"], "severity_label": types.severity_labels[s["severity"]], "days_left": s["days_left"],
                   "reply_due": a["received"] + timedelta(days=types.cfg["reply_days"]), "reasons": s["reasons"],
                   "uk_status": s["uk_status"], "citizen_status": s["citizen_status"], "uk_due": s["uk_due"], "knm_date": s["knm_date"]} if s else None),
        "hints": hints,
        "events": [{"id": e["id"], "type": e["type"], "title": EVENT_TYPES.get(e["type"], e["type"]), "payload": e["payload"],
                    "author": e["author"], "date": e["event_date"], "due_date": e["due_date"]} for e in events],
        "house": house,
        "house_timeline": house_timeline(conn, a["house_id"], exclude_appeal=a["id"]),
    }


@app.get("/api/appeals/{appeal_id}", summary="Карточка обращения с историей дома")
def get_appeal(appeal_id: int):
    with pool.connection() as conn:
        return appeal_detail(conn, appeal_id)


class NewAppeal(BaseModel):
    text: str
    address: Optional[str] = None      # «ул. Ленина, д. 15» — как в обращениях
    house_id: Optional[int] = None
    municipality: str = "27701000"     # по умолчанию Калининград
    applicant: Optional[str] = None
    topic: Optional[str] = None
    source: str = "ввод вручную"
    assignee: int = 1


def find_house(conn, municipality, address):
    """Дом по адресу из обращения: сначала как написано (в том числе среди известных написаний), потом по улице и номеру."""
    if not address:
        return None
    address = address.strip()
    row = conn.execute("select id from houses where municipality = %s and (lower(address) = lower(%s) or %s = any(aliases)) order by houseguid nulls last limit 1",
                       [municipality, address, address]).fetchone()
    if row:
        return row["id"]
    street, house = split_appeal_address(address)
    h, st, tp = norm_house(house), norm_street(street), street_type(street)
    if not h or not st:
        return None
    key = st.split()[-1]
    # сначала полное название улицы, потом последнее слово («юрия гагарина» и «гагарина»); в каждом — точный номер, потом диапазон
    found = {(full, fit): set() for full in (True, False) for fit in ("точное", "диапазон")}
    for r in conn.execute("""select id, address, aliases from houses where municipality = %s
                             and (lower(address) like %s or lower(coalesce(array_to_string(aliases, ' '), '')) like %s)""",
                          [municipality, f"%{key}%", f"%{key}%"]):
        for variant in [r["address"]] + (r["aliases"] or []):
            s2, h2 = split_appeal_address(variant)
            fit = house_fits(h, norm_house(h2))
            n2 = norm_street(s2)
            if fit and street_type(s2) == tp and n2.split()[-1:] == [key]:
                found[(n2 == st, fit)].add(r["id"])
    for ids in found.values():
        if ids:
            return ids.pop() if len(ids) == 1 else None  # несколько разных домов — не угадываем
    return None


@app.post("/api/appeals", summary="Новое обращение: сразу получает тип проблемы, приоритет и место в очереди")
def create_appeal(body: NewAppeal):
    clean = scrub(body.text)
    problem = types.classify(clean["text"], body.topic or "")
    apartment = clean["apartment"]
    if body.address:  # «ул. Гайдара, д. 90, кв. 32»: квартира — в своё поле, в адресе дома её быть не должно
        apartment = apartment or extract_apartment(body.address)
        body.address = re.sub(r"[,\s]+(кв|квартира)\b\.?\s*\S+\s*$", "", body.address.strip(), flags=re.I)
    with pool.connection() as conn:
        today = today_of(conn)
        hid = body.house_id or find_house(conn, body.municipality, body.address)
        if hid is None and body.address:
            terr = conn.execute("select territory from houses where municipality = %s and territory is not null limit 1", [body.municipality]).fetchone()
            hid = conn.execute("insert into houses (municipality, territory, address, uk_match) values (%s, %s, %s, 'нет') on conflict (municipality, address) do update set address = excluded.address returning id",
                               [body.municipality, terr["territory"] if terr else None, body.address.strip()]).fetchone()["id"]
        row = conn.execute(
            """insert into appeals (source, received, subject, subsubject, municipality, house_id, address, applicant, description, apartment,
                                    problem_code, problem_by, is_open, assignee)
               values (%s, %s, 'Многоквартирные дома', %s, %s, %s, %s, %s, %s, %s, %s, 'правила', true, %s) returning id""",
            [body.source, today, body.topic or problem["label"], body.municipality, hid, body.address, body.applicant, body.text,
             apartment, problem["code"], body.assignee]).fetchone()
        conn.execute("insert into jobs (kind, appeal_id) values ('analyze', %s)", [row["id"]])
        recompute(conn, [row["id"]], today=today, types=types)
        return appeal_detail(conn, row["id"]) | {"personal_data_found": clean["found"]}


class DraftRequest(BaseModel):
    kind: str = "uk_request"            # uk_request | info_letter | citizen_answer
    citizen_kind: Optional[str] = None  # uk_letter_sent | knm_planned | prescription_active
    uk_inn: Optional[str] = None        # если УК выбрана вручную


@app.post("/api/appeals/{appeal_id}/draft", summary="Черновик письма: запрос в УК, информационное письмо или ответ заявителю")
def draft(appeal_id: int, body: DraftRequest):
    with pool.connection() as conn:
        d = appeal_detail(conn, appeal_id)
        today = today_of(conn)
        uk = (d["house"] or {}).get("uk")
        if body.uk_inn:
            uk = conn.execute("select inn, name, email from companies where inn = %s", [body.uk_inn]).fetchone()
        problem = types.describe(d["problem"]["code"], d["topic"] or "")
        # в письме — адрес из обращения («д. 59» точнее, чем дом «57-63»); если он набран от руки не по форме — адрес дома из реестра
        house_address = (d["house"] or {}).get("address") or ""
        address = d["address"] if d["address"] and (", д. " in d["address"] or not house_address) else house_address
        if body.kind == "uk_request":
            return uk_request(problem, address, d["apartment"], uk, today, types.cfg["uk_answer_days"], about=d["problem"]["about"] or "")
        if body.kind == "info_letter":
            return info_letter(problem, address, uk, about=d["problem"]["about"] or "")
        if body.kind == "citizen_answer":
            kind = body.citizen_kind or "uk_letter_sent"
            pres = [p for p in (d["house"] or {}).get("active_prescriptions", []) if p["violation_type"] == d["topic"]] or (d["house"] or {}).get("active_prescriptions", [])
            return citizen_answer(kind, address, (uk or {}).get("name") or "", knm_date=(d["state"] or {}).get("knm_date"),
                                  prescription_deadline=pres[0]["deadline_date"] if pres else None)
        raise HTTPException(400, "Неизвестный вид письма")


class NewEvent(BaseModel):
    type: str
    payload: dict[str, Any] = {}
    author: Optional[int] = None


@app.post("/api/appeals/{appeal_id}/events", summary="Действие инспектора: отправил запрос, отметил ответ, назначил проверку и т. д.")
def add_event(appeal_id: int, body: NewEvent):
    if body.type not in EVENT_TYPES:
        raise HTTPException(400, f"Неизвестное действие. Доступны: {', '.join(EVENT_TYPES)}")
    with pool.connection() as conn:
        a = conn.execute("select id, house_id from appeals where id = %s", [appeal_id]).fetchone()
        if not a:
            raise HTTPException(404, "Обращение не найдено")
        today = today_of(conn)
        due = None
        if body.type == "uk_request_sent":
            due = add_workdays(today, types.cfg["uk_answer_days"])
        elif body.type == "knm_planned":
            if not body.payload.get("date"):
                raise HTTPException(400, "Для контрольного мероприятия нужна дата: payload.date")
            due = date.fromisoformat(body.payload["date"])
        elif body.type == "assigned":
            conn.execute("update appeals set assignee = %s where id = %s", [int(body.payload["inspector"]), appeal_id])
        elif body.type == "problem_changed":
            if body.payload.get("code") not in types.by_code:
                raise HTTPException(400, "Неизвестный тип проблемы")
            conn.execute("update appeals set problem_code = %s, problem_by = 'инспектор' where id = %s", [body.payload["code"], appeal_id])
        elif body.type == "closed":
            conn.execute("update appeals set is_open = false, closed_at = %s where id = %s", [today, appeal_id])
        elif body.type == "reopened":
            conn.execute("update appeals set is_open = true, closed_at = null where id = %s", [appeal_id])
        conn.execute("insert into events (appeal_id, house_id, type, payload, author, event_date, due_date) values (%s, %s, %s, %s::jsonb, %s, %s, %s)",
                     [appeal_id, a["house_id"], body.type, json.dumps(body.payload, ensure_ascii=False), body.author, today, due])
        recompute(conn, [appeal_id], today=today, types=types)
        return appeal_detail(conn, appeal_id)


@app.get("/api/houses", summary="Поиск дома по адресу")
def find_houses(search: str = "", limit: int = Query(15, le=50)):
    words = [w for w in search.replace(",", " ").split() if w]
    if not words:
        return []
    cond = " and ".join(["(h.address || ' ' || coalesce(array_to_string(h.aliases, ' '), '')) ilike %s"] * len(words))
    with pool.connection() as conn:
        return conn.execute(f"""select h.id, h.address, h.territory, h.municipality, c.name as uk_name
                                from houses h left join companies c on c.inn = h.uk_inn where {cond}
                                order by (h.municipality = '27701000') desc, (h.houseguid is null), length(h.address), h.address limit %s""",
                            [f"%{w}%" for w in words] + [limit]).fetchall()


@app.get("/api/houses/{house_id}", summary="Карточка дома")
def get_house(house_id: int):
    with pool.connection() as conn:
        today = today_of(conn)
        h = house_summary(conn, house_id, today)
        if not h:
            raise HTTPException(404, "Дом не найден")
        monthly = month_series(conn, today, "select date_trunc('month', received)::date as m, count(*) n from appeals where received between %s and %s and house_id = %s group by 1", [house_id])
        opened = conn.execute(QUEUE_SQL + " where a.is_open and a.house_id = %s order by s.score desc", [house_id]).fetchall()
        return h | {"monthly": monthly, "open_appeals": [queue_row(r) for r in opened],
                    "timeline": house_timeline(conn, house_id, limit=60), "timeline_total": house_timeline_total(conn, house_id)}


@app.get("/api/companies", summary="Поиск управляющей компании по названию или ИНН")
def find_companies(search: str = "", limit: int = Query(20, le=50)):
    with pool.connection() as conn:
        return conn.execute("select inn, name, email, territory, houses_count, rating_score from companies where name ilike %s or inn like %s order by houses_count desc nulls last limit %s",
                            [f"%{search}%", f"{search}%", limit]).fetchall()


@app.get("/api/companies/{inn}", summary="Карточка управляющей компании")
def get_company(inn: str):
    with pool.connection() as conn:
        today = today_of(conn)
        c = conn.execute("select * from companies where inn = %s", [inn]).fetchone()
        if not c:
            raise HTTPException(404, "Организация не найдена")
        st = conn.execute("""select count(distinct h.id) filter (where a.received >= %s::date - 365) as houses_with_appeals,
                                    count(a.id) filter (where a.received >= %s::date - 365) as appeals_365d,
                                    count(a.id) filter (where a.received >= %s::date - 90) as appeals_90d,
                                    count(a.id) filter (where a.is_open) as open_now
                             from houses h left join appeals a on a.house_id = h.id where h.uk_inn = %s""", [today, today, today, inn]).fetchone()
        cases = conn.execute("select count(*) n, coalesce(sum(fine), 0) fines, coalesce(sum(paid), 0) paid, count(*) filter (where trigger = 'не исполнено предписание') as not_fulfilled from cases where uk_inn = %s", [inn]).fetchone()
        pres = conn.execute("select status, count(*) n from prescriptions where uk_inn = %s group by 1 order by 2 desc", [inn]).fetchall()
        top = conn.execute("""select h.id, h.address, count(*) n, count(distinct a.applicant) applicants from houses h join appeals a on a.house_id = h.id
                              where h.uk_inn = %s and a.received >= %s::date - 365 group by h.id, h.address order by n desc limit 10""", [inn, today]).fetchall()
        monthly = month_series(conn, today, """select date_trunc('month', a.received)::date as m, count(*) n from houses h join appeals a on a.house_id = h.id
                                               where a.received between %s and %s and h.uk_inn = %s group by 1""", [inn])
        return {"inn": c["inn"], "name": c["name"], "name_full": c["name_full"], "type": c["type"], "territory": c["territory"],
                "legal_address": c["legal_address"], "phone": c["phone"], "email": c["email"], "site": c["site"],
                "houses_count": c["houses_count"], "rating": rating_of(conn, c["rating_score"], c["rating_rank"]),
                "stats": st, "cases": cases, "prescriptions": pres, "top_houses": top, "monthly": monthly}


@app.get("/api/deadlines", summary="Все сроки одним списком: ответы, проверки, предписания")
def deadlines(days: int = 14, assignee: Optional[int] = None, limit: int = Query(1000, le=5000)):
    with pool.connection() as conn:
        today = today_of(conn)
        until = today + timedelta(days=days)
        items = []
        flt, p = ("and a.assignee = %s", [assignee]) if assignee else ("", [])
        for r in conn.execute(f"""select a.id, a.address, a.received, a.assignee, a.problem_code, a.subsubject, s.uk_due, s.knm_date, s.citizen_status
                                  from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open {flt}""", p):
            reply = r["received"] + timedelta(days=types.cfg["reply_days"])
            base = {"appeal_id": r["id"], "address": r["address"], "assignee": r["assignee"], "title": problem_label(r["problem_code"], r["subsubject"])}
            if r["citizen_status"] != "итоговый ответ" and reply <= until:
                items.append({"date": reply, "kind": "ответ заявителю", **base})
            if r["uk_due"] and r["uk_due"] <= until:
                items.append({"date": r["uk_due"], "kind": "ответ УК", **base})
            if r["knm_date"] and r["knm_date"] <= until:
                items.append({"date": r["knm_date"], "kind": "контрольное мероприятие", **base})
        flt, p = ("and p.inspector = %s", [assignee]) if assignee else ("", [])
        for r in conn.execute(f"""select p.id, p.deadline_date, p.check_date, p.status, p.violation_type, p.inspector, p.is_demo, h.id as house_id, h.address
                                  from prescriptions p left join houses h on h.id = p.house_id
                                  where p.status in ('действует', 'срок истёк, проверка не проведена') {flt}""", p):
            base = {"prescription_id": r["id"], "house_id": r["house_id"], "address": r["address"], "assignee": r["inspector"],
                    "title": r["violation_type"], "demo": r["is_demo"]}
            if r["status"] == "действует" and r["deadline_date"] <= until:
                items.append({"date": r["deadline_date"], "kind": "срок предписания", **base})
            if r["check_date"] and r["check_date"] <= until:
                items.append({"date": r["check_date"], "kind": "проверка предписания", **base})
        for it in items:
            it["overdue"] = it["date"] < today
            it["days"] = (it["date"] - today).days
        items.sort(key=lambda x: x["date"])
        return {"today": today, "until": until, "total": len(items), "overdue": sum(i["overdue"] for i in items), "items": items[:limit]}


@app.get("/api/visits", summary="Выезды на день и порядок объезда")
def visits(day: Optional[date] = None, inspector: Optional[int] = None, start_lat: Optional[float] = None, start_lon: Optional[float] = None):
    with pool.connection() as conn:
        day = day or today_of(conn)
        start_lat = start_lat if start_lat is not None else settings.get_float("START_LAT")
        start_lon = start_lon if start_lon is not None else settings.get_float("START_LON")
        pts = []
        flt, p = ("and p.inspector = %s", [inspector]) if inspector else ("", [])
        for r in conn.execute(f"""select p.id, p.violation_type, p.is_demo, p.inspector, h.id as house_id, h.address, h.lat, h.lon from prescriptions p join houses h on h.id = p.house_id
                                  where p.check_date = %s and p.status in ('действует', 'срок истёк, проверка не проведена') {flt}""", [day] + p):
            pts.append({"kind": "проверка предписания", "title": r["violation_type"], "prescription_id": r["id"], "house_id": r["house_id"], "address": r["address"], "lat": r["lat"], "lon": r["lon"], "demo": r["is_demo"], "inspector": r["inspector"]})
        flt, p = ("and a.assignee = %s", [inspector]) if inspector else ("", [])
        for r in conn.execute(f"""select a.id, a.subsubject, a.assignee, h.id as house_id, h.address, h.lat, h.lon from appeal_state s join appeals a on a.id = s.appeal_id
                                  join houses h on h.id = a.house_id where s.knm_date = %s {flt}""", [day] + p):
            pts.append({"kind": "контрольное мероприятие", "title": r["subsubject"], "appeal_id": r["id"], "house_id": r["house_id"], "address": r["address"], "lat": r["lat"], "lon": r["lon"], "inspector": r["assignee"]})
        # порядок считаем по домам с координатами; остальные встают в конец списка
        located = [x for x in pts if x["lat"] is not None and x["lon"] is not None]
        unknown = sorted((x for x in pts if x["lat"] is None or x["lon"] is None), key=lambda x: x["address"] or "")
        km, note = None, None
        if located and start_lat is not None and start_lon is not None:
            res = best_order((start_lat, start_lon), [(x["lat"], x["lon"]) for x in located])
            located, km = [located[i] for i in res["order"]], res["km"]
            if unknown:
                note = f"Без координат: {len(unknown)}. Эти адреса стоят в конце списка и в маршрут не входят."
        else:
            located.sort(key=lambda x: x["address"] or "")
            if pts:
                note = "Порядок не оптимизирован: нужны координаты домов и точка старта"
        return {"day": day, "ordered": km is not None, "km_straight": km, "points": located + unknown,
                "start": {"lat": start_lat, "lon": start_lon} if start_lat is not None and start_lon is not None else None,
                "note": note}


@app.get("/api/load", summary="Нагрузка по специалистам")
def load():
    with pool.connection() as conn:
        today = today_of(conn)
        rows = conn.execute("""select i.id, i.name,
                                      count(a.id) as open, count(a.id) filter (where s.severity >= 2) as urgent,
                                      count(a.id) filter (where s.days_left <= 5) as reply_soon
                               from inspectors i left join appeals a on a.assignee = i.id and a.is_open
                               left join appeal_state s on s.appeal_id = a.id group by i.id, i.name order by i.id""").fetchall()
        v = {r["inspector"]: r["n"] for r in conn.execute("select inspector, count(*) n from prescriptions where check_date between %s and %s::date + 7 and status in ('действует', 'срок истёк, проверка не проведена') group by 1", [today, today])}
        for r in conn.execute("""select a.assignee, count(*) n from appeal_state s join appeals a on a.id = s.appeal_id
                                 where a.is_open and s.knm_date between %s and %s::date + 7 group by 1""", [today, today]):
            v[r["assignee"]] = v.get(r["assignee"], 0) + r["n"]
        for r in rows:
            r["visits_7d"] = v.get(r["id"], 0)
        avg = sum(r["open"] for r in rows) / max(1, len(rows))
        for r in rows:
            r["overloaded"] = r["open"] > 1.5 * avg and r["open"] >= 10
        return {"today": today, "average_open": round(avg, 1), "inspectors": rows}


class TodayBody(BaseModel):
    today: date


@app.post("/api/admin/today", summary="Сменить «сегодня» прототипа и пересчитать очередь")
def set_today(body: TodayBody):
    with pool.connection() as conn:
        conn.execute("insert into meta values ('today', %s) on conflict (key) do update set value = excluded.value", [body.today.isoformat()])
        n = recompute(conn, today=body.today, types=types)
        return {"today": body.today, "recomputed": n}


# --- раздача собранного интерфейса: web/dist после npm run build ---
WEB_DIST = os.path.join(settings.ROOT, "web", "dist")
if os.path.isdir(os.path.join(WEB_DIST, "assets")):
    app.mount("/assets", StaticFiles(directory=os.path.join(WEB_DIST, "assets")), name="assets")

    @app.get("/{path:path}", include_in_schema=False)
    def spa(path: str):
        if path.startswith("api/"):
            raise HTTPException(404, "Нет такого запроса")
        file = os.path.join(WEB_DIST, path)
        if path and os.path.isfile(file) and os.path.realpath(file).startswith(os.path.realpath(WEB_DIST) + os.sep):
            return FileResponse(file)
        return FileResponse(os.path.join(WEB_DIST, "index.html"))
