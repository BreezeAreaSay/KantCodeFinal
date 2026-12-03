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

from fastapi import FastAPI, HTTPException, Query, Request
from fastapi.concurrency import run_in_threadpool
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
from core.intake import MAX_BYTES, MINISTRY_TOPICS, BadFile, TooLarge, cell, dup_key, parse_date, read_table
from core.letters import CITIZEN_KINDS, add_workdays, citizen_answer, info_letter, uk_request
from core.problems import ProblemTypes
from core.route import best_order
from core.state import recompute, today_of
from core.steps import UK_PENDING, brief, ddmm, next_step, pending_same
from core.workload import plan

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


def same_problem(a, b):
    """Один ли тип проблемы у двух обращений. У обращений без своего типа (code = topic) типом служит тема."""
    return (a["problem_code"], problem_label(a["problem_code"], a["subsubject"])) == (b["problem_code"], problem_label(b["problem_code"], b["subsubject"]))


def queue_rows(conn, rows):
    """Строки очереди с полем brief. Ему нужны два добора: день запроса в УК и запросы по другим обращениям тех же домов."""
    waiting = [r["id"] for r in rows if r["uk_status"] == "ждём ответ"]
    sent = {e["appeal_id"]: e["event_date"] for e in conn.execute(
        """select distinct on (appeal_id) appeal_id, event_date from events
           where appeal_id = any(%s) and type = 'uk_request_sent' order by appeal_id, id desc""", [waiting])} if waiting else {}
    houses = sorted({r["house_id"] for r in rows if r["house_id"] and r["uk_status"] == "нет запроса"})
    pending = {}
    if houses:
        for o in conn.execute("""select a.id, a.house_id, a.problem_code, a.subsubject from appeal_state s join appeals a on a.id = s.appeal_id
                                 where a.is_open and a.house_id = any(%s) and s.uk_status = any(%s)""", [houses, list(UK_PENDING)]):
            pending.setdefault(o["house_id"], []).append(o)
    out = []
    for r in rows:
        asked = any(o["id"] != r["id"] and same_problem(o, r) for o in pending.get(r["house_id"], ()))
        out.append(queue_row(r) | {"brief": brief(r, sent.get(r["id"]), asked)})
    return out


def queue_counts(conn, assignee=None):
    """Счётчики над очередью: по всем специалистам или по одному."""
    flt, p = (" and a.assignee = %s", [assignee]) if assignee else ("", [])
    return conn.execute(
        f"""select count(*) as open,
                   count(*) filter (where s.days_left < 0) as reply_overdue,
                   count(*) filter (where s.days_left between 0 and 5) as reply_soon,
                   count(*) filter (where s.severity >= 2) as urgent,
                   count(*) filter (where s.uk_status = 'ответа нет, срок вышел') as uk_overdue,
                   count(*) filter (where s.uk_status = 'ждём ответ') as uk_waiting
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
          urgent: bool = False, soon: bool = False, uk_waiting: bool = False,
          limit: int = Query(50, le=200), offset: int = 0):
    where, params = ["a.is_open"], []
    for cond, val in (("a.assignee = %s", assignee), ("h.territory = %s", territory), ("s.severity = %s", severity),
                      ("s.uk_status = %s", uk_status), ("s.citizen_status = %s", citizen_status),
                      ("s.uk_status = any(%s)", list(UK_PENDING) if uk_waiting else None)):
        if val is not None:
            where.append(cond); params.append(val)
    where += ["s.severity >= 2"] * urgent + ["s.days_left <= 5"] * soon
    w = " where " + " and ".join(where)
    with pool.connection() as conn:
        total = conn.execute("select count(*) n from appeal_state s join appeals a on a.id = s.appeal_id left join houses h on h.id = a.house_id" + w, params).fetchone()["n"]
        rows = conn.execute(QUEUE_SQL + w + " order by s.score desc, a.received, a.id limit %s offset %s", params + [limit, offset]).fetchall()
        counts = queue_counts(conn, assignee)
        return {"total": total, "counts": counts, "items": queue_rows(conn, rows)}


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


def related_open(conn, a):
    """Другие открытые обращения по тому же дому, от большего балла к меньшему."""
    if not a["house_id"]:
        return []
    rows = conn.execute("""select a.id, a.received, a.problem_code, a.subsubject, a.assignee, s.severity, s.days_left,
                                  s.uk_status, s.uk_due, s.citizen_status, s.knm_date
                           from appeal_state s join appeals a on a.id = s.appeal_id
                           where a.is_open and a.house_id = %s and a.id <> %s order by s.score desc, a.received, a.id""", [a["house_id"], a["id"]])
    return [{"id": r["id"], "received": r["received"],
             "problem": {"code": r["problem_code"], "label": problem_label(r["problem_code"], r["subsubject"])},
             "same_problem": same_problem(r, a), "assignee": r["assignee"], "severity": r["severity"], "days_left": r["days_left"],
             "uk_status": r["uk_status"], "uk_due": r["uk_due"], "citizen_status": r["citizen_status"], "knm_date": r["knm_date"]} for r in rows]


def earliest_knm(related):
    """Обращение дома с самой ранней назначенной проверкой: её дату можно сообщить и другим заявителям."""
    return min((o for o in related if o["knm_date"]), key=lambda o: o["knm_date"], default=None)


def appeal_detail(conn, appeal_id):
    a = conn.execute("select * from appeals where id = %s", [appeal_id]).fetchone()
    if not a:
        raise HTTPException(404, "Обращение не найдено")
    today = today_of(conn)
    s = conn.execute("select * from appeal_state where appeal_id = %s", [appeal_id]).fetchone()
    problem = types.describe(a["problem_code"], a["subsubject"] or "")
    house = house_summary(conn, a["house_id"], today)
    events = conn.execute("select id, type, payload, author, event_date, due_date from events where appeal_id = %s order by id", [appeal_id]).fetchall()
    related = related_open(conn, a)
    reply_due = a["received"] + timedelta(days=types.cfg["reply_days"])
    hints = []
    if a["is_open"] and s:
        # подсказки о соседних обращениях нужны, пока по этому своего запроса и своей проверки нет
        asked = pending_same(related) if s["uk_status"] == "нет запроса" else None
        if asked:
            hints.append({"code": "house_request_pending", "text": f"По этому дому уже отправлен запрос в УК по такой же проблеме (обращение № {asked['id']}, ждём ответ до {ddmm(asked['uk_due'])}). Второй запрос не нужен: ответ подойдёт и для этого обращения."})
        knm = None if s["knm_date"] else earliest_knm(related)
        if knm:
            hints.append({"code": "house_knm_planned", "text": f"По этому дому назначена проверка на {ddmm(knm['knm_date'])} (обращение № {knm['id']}). Заявителю можно сообщить её дату.",
                          "suggest": {"draft": "citizen_answer", "citizen_kind": "knm_planned"}})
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
                   "reply_due": reply_due, "reasons": s["reasons"],
                   "uk_status": s["uk_status"], "citizen_status": s["citizen_status"], "uk_due": s["uk_due"], "knm_date": s["knm_date"]} if s else None),
        "hints": hints,
        "events": [{"id": e["id"], "type": e["type"], "title": EVENT_TYPES.get(e["type"], e["type"]), "payload": e["payload"],
                    "author": e["author"], "date": e["event_date"], "due_date": e["due_date"]} for e in events],
        "house": house,
        "house_timeline": house_timeline(conn, a["house_id"], exclude_appeal=a["id"]),
        "related_open": related,
        "next_step": next_step(s, (house or {}).get("uk"), related, reply_due) if a["is_open"] and s else None,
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


def house_entry(r):
    """Дом в памяти одной загрузки файла: те же строчные написания, по которым дом ищет база."""
    return {"id": r["id"], "address": r["address"], "aliases": r["aliases"] or [], "houseguid": r["houseguid"],
            "low": r["address"].lower(), "aliases_low": " ".join(r["aliases"] or []).lower()}


def find_house(conn, municipality, address, houses=None):
    """Дом по адресу из обращения: сначала как написано (в том числе среди известных написаний), потом по улице и номеру.

    houses — дома муниципалитета, уже прочитанные из базы (house_entry): при загрузке файла база на каждой строке не спрашивается.
    """
    if not address:
        return None
    address = address.strip()
    if houses is None:
        row = conn.execute("select id from houses where municipality = %s and (lower(address) = lower(%s) or %s = any(aliases)) order by houseguid nulls last limit 1",
                           [municipality, address, address]).fetchone()
    else:
        low = address.lower()
        row = min((r for r in houses if r["low"] == low or address in r["aliases"]), key=lambda r: r["houseguid"] is None, default=None)
    if row:
        return row["id"]
    street, house = split_appeal_address(address)
    h, st, tp = norm_house(house), norm_street(street), street_type(street)
    if not h or not st:
        return None
    key = st.split()[-1]
    # сначала полное название улицы, потом последнее слово («юрия гагарина» и «гагарина»); в каждом — точный номер, потом диапазон
    found = {(full, fit): set() for full in (True, False) for fit in ("точное", "диапазон")}
    near = conn.execute("""select id, address, aliases from houses where municipality = %s
                           and (lower(address) like %s or lower(coalesce(array_to_string(aliases, ' '), '')) like %s)""",
                        [municipality, f"%{key}%", f"%{key}%"]) if houses is None else [r for r in houses if key in r["low"] or key in r["aliases_low"]]
    for r in near:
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


def house_address(address):
    """«ул. Гайдара, д. 90, кв. 32» -> «ул. Гайдара, д. 90»: квартира хранится в своём поле, в адресе дома её быть не должно."""
    return re.sub(r"[,\s]+(кв|квартира)\b\.?\s*\S+\s*$", "", address.strip(), flags=re.I) if address else address


def new_batch(conn):
    """Память одной загрузки файла: дома и нагрузка специалистов читаются из базы один раз, а не на каждой строке."""
    houses = {}
    for r in conn.execute("select id, municipality, address, aliases, houseguid from houses order by id"):
        houses.setdefault(r["municipality"], []).append(house_entry(r))
    return {"houses": houses, "found": {}, "load": open_by_inspector(conn)}


def house_for(conn, municipality, address, batch=None):
    """Дом обращения: найденный по адресу, а если такого нет — новая запись без УК.

    При загрузке файла (batch) дом не заводится, когда в адресе нет номера: в выгрузках бывает одна улица,
    и такое обращение остаётся без дома.
    """
    if batch is None:
        hid = find_house(conn, municipality, address)
    elif (municipality, address) in batch["found"]:
        return batch["found"][municipality, address]
    else:
        hid = find_house(conn, municipality, address, batch["houses"].get(municipality, []))
    if hid is None and address and not (batch is not None and norm_house(split_appeal_address(address.strip())[1]) is None):
        terr = conn.execute("select territory from houses where municipality = %s and territory is not null limit 1", [municipality]).fetchone()
        new = conn.execute("""insert into houses (municipality, territory, address, uk_match) values (%s, %s, %s, 'нет')
                              on conflict (municipality, address) do update set address = excluded.address
                              returning id, address, aliases, houseguid""", [municipality, terr["territory"] if terr else None, address.strip()]).fetchone()
        hid = new["id"]
        if batch is not None:
            batch["houses"].setdefault(municipality, []).append(house_entry(new))
    if batch is not None:
        batch["found"][municipality, address] = hid
    return hid


def pick_assignee(conn, house_id, load=None):
    """Кому отдать новое обращение: тому, кто уже ведёт открытые по этому дому, иначе — у кого открытых меньше всего.

    load — число открытых у каждого специалиста, если оно уже прочитано (загрузка файла): тогда счёт ведётся в памяти.
    """
    row = conn.execute("""select assignee from appeals where is_open and house_id = %s and assignee is not null
                          group by assignee order by count(*) desc, assignee limit 1""", [house_id]).fetchone() if house_id else None
    opened = load if load is not None else open_by_inspector(conn)
    who = row["assignee"] if row else min(opened, key=lambda i: (opened[i], i), default=None)
    if who in opened:
        opened[who] += 1
    return who


def add_appeal(conn, today, text, address=None, house_id=None, municipality="27701000", applicant=None, topic=None,
               source="ввод вручную", assignee=None, received=None, subject="Многоквартирные дома", answer=None, is_open=True, batch=None):
    """Общая дорога нового обращения, введённого вручную или загруженного файлом: обезличивание, тип проблемы, дом,
    запись в базу и задание для модели. Приоритет считает вызывающий: для файла — один раз в конце.

    assignee = None — исполнителя открытому обращению подбирает pick_assignee. batch — память загрузки файла (new_batch).
    """
    clean = scrub(text)
    problem = types.classify(clean["text"], topic or "")
    apartment = clean["apartment"]
    if address:
        apartment = apartment or extract_apartment(address)
        address = house_address(address)
    hid = house_id or house_for(conn, municipality, address, batch)
    if is_open and assignee is None:
        assignee = pick_assignee(conn, hid, batch and batch["load"])
    row = conn.execute(
        """insert into appeals (source, received, subject, subsubject, municipality, house_id, address, applicant, description, answer, apartment,
                                problem_code, problem_by, is_open, assignee)
           values (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, 'правила', %s, %s) returning id""",
        [source, received or today, subject, topic or problem["label"], municipality, hid, address, applicant, text, answer,
         apartment, problem["code"], is_open, assignee if is_open else None]).fetchone()
    if is_open:
        conn.execute("insert into jobs (kind, appeal_id) values ('analyze', %s)", [row["id"]])
    return {"id": row["id"], "house_id": hid, "personal_data_found": clean["found"]}


@app.post("/api/appeals", summary="Новое обращение: сразу получает тип проблемы, приоритет и место в очереди")
def create_appeal(body: NewAppeal):
    with pool.connection() as conn:
        today = today_of(conn)
        new = add_appeal(conn, today, body.text, body.address, body.house_id, body.municipality, body.applicant, body.topic, body.source, body.assignee)
        recompute(conn, [new["id"]], today=today, types=types)
        return appeal_detail(conn, new["id"]) | {"personal_data_found": new["personal_data_found"]}


def import_table(filename, data):
    """Загрузка файла целиком в одной транзакции: либо добавились все подходящие строки, либо ни одной."""
    try:
        columns, rows = read_table(filename, data)
    except TooLarge as e:
        raise HTTPException(413, str(e))
    except BadFile as e:
        raise HTTPException(400, str(e))
    out = {"rows": len(rows), "added": 0, "opened": 0, "history": 0, "duplicates": 0, "no_text": 0, "no_house": 0}
    with pool.connection() as conn:
        today = today_of(conn)
        items = []
        for r in rows:
            received = parse_date(r.get("appeal_date")) or today
            items.append(r | {"text": cell(r["description"]), "address": cell(r.get("address")) or None,
                              "applicant": cell(r.get("applicant_name")) or None, "received": min(received, today)})
        # дубли ищем среди обращений тех же дней: по индексу appeals (received), а не по всей таблице
        days = sorted({i["received"] for i in items if i["text"]})
        known = {dup_key(o["received"], o["applicant"], house_address(o["address"]), o["description"])
                 for o in conn.execute("select received, applicant, address, description from appeals where received = any(%s)", [days])}
        added, opened, batch = [], [], new_batch(conn)
        for i in items:
            if not i["text"]:
                out["no_text"] += 1
                continue
            key = dup_key(i["received"], i["applicant"], house_address(i["address"]), i["text"])
            if key in known:
                out["duplicates"] += 1
                continue
            known.add(key)
            subject, answer = cell(i.get("subject")), cell(i.get("answer"))
            is_open = not answer and ("subject" not in columns or subject in MINISTRY_TOPICS)
            new = add_appeal(conn, today, i["text"], i["address"], municipality=cell(i.get("municipality")) or "27701000",
                             applicant=i["applicant"], topic=cell(i.get("subsubject")) or None, source="ПОС", received=i["received"],
                             subject=(subject or None) if "subject" in columns else "Многоквартирные дома", answer=answer or None,
                             is_open=is_open, batch=batch)
            added.append(new["id"])
            if is_open:
                opened.append(new["id"])
        if opened:
            recompute(conn, opened, today=today, types=types)
        out["added"], out["opened"], out["history"] = len(added), len(opened), len(added) - len(opened)
        out["no_house"] = conn.execute("""select count(*) n from appeals a left join houses h on h.id = a.house_id
                                          where a.id = any(%s) and h.houseguid is null""", [added]).fetchone()["n"]
        top = conn.execute(QUEUE_SQL + " where a.id = any(%s) order by s.score desc, a.received, a.id limit 5", [opened]).fetchall()
        return out | {"top": queue_rows(conn, top)}


@app.post("/api/import", summary="Загрузка обращений файлом: .csv, .xlsx или .parquet",
          openapi_extra={"requestBody": {"required": True, "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}}})
async def import_file(request: Request, filename: str):
    data = bytearray()
    async for chunk in request.stream():
        data += chunk
        if len(data) > MAX_BYTES:
            raise HTTPException(413, "Файл больше 50 МБ")
    # разбор файла и запись в базу — в рабочем потоке, как остальные запросы: они не должны держать цикл событий
    return await run_in_threadpool(import_table, filename, bytes(data))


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
        to_inn = {"to_inn": (uk or {}).get("inn")}
        if body.kind == "uk_request":
            return uk_request(problem, address, d["apartment"], uk, today, types.cfg["uk_answer_days"], about=d["problem"]["about"] or "") | to_inn
        if body.kind == "info_letter":
            return info_letter(problem, address, uk, about=d["problem"]["about"] or "") | to_inn
        if body.kind == "citizen_answer":
            kind = body.citizen_kind or "uk_letter_sent"
            pres = [p for p in (d["house"] or {}).get("active_prescriptions", []) if p["violation_type"] == d["topic"]] or (d["house"] or {}).get("active_prescriptions", [])
            # своей проверки нет — заявителю сообщаем дату проверки, назначенной по другому обращению этого дома
            knm = (d["state"] or {}).get("knm_date") or (earliest_knm(d["related_open"]) or {}).get("knm_date")
            return citizen_answer(kind, address, (uk or {}).get("name") or "", knm_date=knm,
                                  prescription_deadline=pres[0]["deadline_date"] if pres else None) | {"to_inn": None}  # получатель — заявитель
        raise HTTPException(400, "Неизвестный вид письма")


class NewEvent(BaseModel):
    type: str
    payload: dict[str, Any] = {}
    author: Optional[int] = None


def record_event(conn, a, kind, payload, author, today):
    """Действие по обращению a (id, house_id): меняет само обращение, если нужно, и пишет строку журнала. Состояние пересчитывает вызывающий."""
    due = None
    if kind == "uk_request_sent":
        due = add_workdays(today, types.cfg["uk_answer_days"])
    elif kind == "knm_planned":
        if not payload.get("date"):
            raise HTTPException(400, "Для контрольного мероприятия нужна дата: payload.date")
        due = date.fromisoformat(payload["date"])
    elif kind == "assigned":
        conn.execute("update appeals set assignee = %s where id = %s", [int(payload["inspector"]), a["id"]])
    elif kind == "problem_changed":
        if payload.get("code") not in types.by_code:
            raise HTTPException(400, "Неизвестный тип проблемы")
        conn.execute("update appeals set problem_code = %s, problem_by = 'инспектор' where id = %s", [payload["code"], a["id"]])
    elif kind == "closed":
        conn.execute("update appeals set is_open = false, closed_at = %s where id = %s", [today, a["id"]])
    elif kind == "reopened":
        conn.execute("update appeals set is_open = true, closed_at = null where id = %s", [a["id"]])
    conn.execute("insert into events (appeal_id, house_id, type, payload, author, event_date, due_date) values (%s, %s, %s, %s::jsonb, %s, %s, %s)",
                 [a["id"], a["house_id"], kind, json.dumps(payload, ensure_ascii=False), author, today, due])


@app.post("/api/appeals/{appeal_id}/events", summary="Действие инспектора: отправил запрос, отметил ответ, назначил проверку и т. д.")
def add_event(appeal_id: int, body: NewEvent):
    if body.type not in EVENT_TYPES:
        raise HTTPException(400, f"Неизвестное действие. Доступны: {', '.join(EVENT_TYPES)}")
    with pool.connection() as conn:
        a = conn.execute("select id, house_id from appeals where id = %s", [appeal_id]).fetchone()
        if not a:
            raise HTTPException(404, "Обращение не найдено")
        today = today_of(conn)
        record_event(conn, a, body.type, body.payload, body.author, today)
        recompute(conn, [appeal_id], today=today, types=types)
        return appeal_detail(conn, appeal_id)


def houses_like(conn, search, limit):
    words = [w for w in search.replace(",", " ").split() if w]
    if not words:
        return []
    cond = " and ".join(["(h.address || ' ' || coalesce(array_to_string(h.aliases, ' '), '')) ilike %s"] * len(words))
    return conn.execute(f"""select h.id, h.address, h.territory, h.municipality, c.name as uk_name
                            from houses h left join companies c on c.inn = h.uk_inn where {cond}
                            order by (h.municipality = '27701000') desc, (h.houseguid is null), length(h.address), h.address limit %s""",
                        [f"%{w}%" for w in words] + [limit]).fetchall()


def companies_like(conn, search, limit):
    return conn.execute("select inn, name, email, territory, houses_count, rating_score from companies where name ilike %s or inn like %s order by houses_count desc nulls last limit %s",
                        [f"%{search}%", f"{search}%", limit]).fetchall()


@app.get("/api/search", summary="Поиск сразу по обращениям, домам и управляющим компаниям")
def search(q: str = ""):
    q = q.strip()
    if len(q) < 2:
        return {"appeals": [], "houses": [], "companies": []}
    with pool.connection() as conn:
        words = q.replace(",", " ").split()
        if re.fullmatch(r"[0-9]+", q):
            # номер целиком и номера, которые с него начинаются: точное совпадение — самое короткое, оно и встанет первым
            found = conn.execute("select id, address, problem_code, subsubject, is_open, received from appeals where id::text like %s order by id limit 6", [q + "%"]).fetchall()
        elif words:
            found = conn.execute(f"""select a.id, a.address, a.problem_code, a.subsubject, a.is_open, a.received
                                     from appeal_state s join appeals a on a.id = s.appeal_id
                                     where a.is_open and {' and '.join(['a.address ilike %s'] * len(words))}
                                     order by s.score desc, a.received, a.id limit 6""", [f"%{w}%" for w in words]).fetchall()
        else:
            found = []
        return {"appeals": [{"id": r["id"], "address": r["address"], "problem_label": problem_label(r["problem_code"], r["subsubject"]),
                             "is_open": r["is_open"], "received": r["received"]} for r in found],
                "houses": houses_like(conn, q, 6), "companies": companies_like(conn, q, 6)}


def hot_houses(conn, today, limit):
    """Дома, где за 90 дней писали разные жильцы: все темы и все территории."""
    return conn.execute("""select h.id as house_id, h.address, h.territory, h.uk_inn, c.name as uk_name,
                                  count(*) as appeals_90d, count(distinct a.applicant) as applicants_90d,
                                  (select count(*) from appeals o where o.house_id = h.id and o.is_open) as open,
                                  max(a.received) as last_received
                           from appeals a join houses h on h.id = a.house_id left join companies c on c.inn = h.uk_inn
                           where a.received >= %s::date - 90 group by h.id, c.name
                           order by applicants_90d desc, appeals_90d desc, h.id limit %s""", [today, limit]).fetchall()


@app.get("/api/houses/hot", summary="Дома, на которые за 90 дней жаловались разные жильцы")
def get_hot_houses(limit: int = Query(30, ge=1, le=100)):
    with pool.connection() as conn:
        return hot_houses(conn, today_of(conn), limit)


@app.get("/api/houses", summary="Поиск дома по адресу")
def find_houses(search: str = "", limit: int = Query(15, le=50)):
    with pool.connection() as conn:
        return houses_like(conn, search, limit)


@app.get("/api/houses/{house_id}", summary="Карточка дома")
def get_house(house_id: int):
    with pool.connection() as conn:
        today = today_of(conn)
        h = house_summary(conn, house_id, today)
        if not h:
            raise HTTPException(404, "Дом не найден")
        monthly = month_series(conn, today, "select date_trunc('month', received)::date as m, count(*) n from appeals where received between %s and %s and house_id = %s group by 1", [house_id])
        opened = conn.execute(QUEUE_SQL + " where a.is_open and a.house_id = %s order by s.score desc", [house_id]).fetchall()
        return h | {"monthly": monthly, "open_appeals": queue_rows(conn, opened),
                    "timeline": house_timeline(conn, house_id, limit=60), "timeline_total": house_timeline_total(conn, house_id)}


@app.get("/api/companies", summary="Поиск управляющей компании по названию или ИНН")
def find_companies(search: str = "", limit: int = Query(20, le=50)):
    with pool.connection() as conn:
        return companies_like(conn, search, limit)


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


def deadline_items(conn, today, until=None, assignee=None):
    """Сроки одним списком по дате: ответы заявителям и УК, проверки, предписания. until = None — без горизонта."""
    def near(d):
        return until is None or d <= until
    items = []
    flt, p = ("and a.assignee = %s", [assignee]) if assignee else ("", [])
    for r in conn.execute(f"""select a.id, a.address, a.received, a.assignee, a.problem_code, a.subsubject, s.uk_due, s.knm_date, s.citizen_status
                              from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open {flt}""", p):
        reply = r["received"] + timedelta(days=types.cfg["reply_days"])
        base = {"appeal_id": r["id"], "address": r["address"], "assignee": r["assignee"], "title": problem_label(r["problem_code"], r["subsubject"])}
        if r["citizen_status"] != "итоговый ответ" and near(reply):
            items.append({"date": reply, "kind": "ответ заявителю", **base})
        if r["uk_due"] and near(r["uk_due"]):
            items.append({"date": r["uk_due"], "kind": "ответ УК", **base})
        if r["knm_date"] and near(r["knm_date"]):
            items.append({"date": r["knm_date"], "kind": "контрольное мероприятие", **base})
    flt, p = ("and p.inspector = %s", [assignee]) if assignee else ("", [])
    for r in conn.execute(f"""select p.id, p.deadline_date, p.check_date, p.status, p.violation_type, p.inspector, p.is_demo, h.id as house_id, h.address
                              from prescriptions p left join houses h on h.id = p.house_id
                              where p.status in ('действует', 'срок истёк, проверка не проведена') {flt}""", p):
        base = {"prescription_id": r["id"], "house_id": r["house_id"], "address": r["address"], "assignee": r["inspector"],
                "title": r["violation_type"], "demo": r["is_demo"]}
        if r["status"] == "действует" and r["deadline_date"] and near(r["deadline_date"]):
            items.append({"date": r["deadline_date"], "kind": "срок предписания", **base})
        if r["check_date"] and near(r["check_date"]):
            items.append({"date": r["check_date"], "kind": "проверка предписания", **base})
    for it in items:
        it["overdue"] = it["date"] < today
        it["days"] = (it["date"] - today).days
    items.sort(key=lambda x: x["date"])
    return items


@app.get("/api/deadlines", summary="Все сроки одним списком: ответы, проверки, предписания")
def deadlines(days: int = 14, assignee: Optional[int] = None, limit: int = Query(1000, le=5000)):
    with pool.connection() as conn:
        today = today_of(conn)
        until = today + timedelta(days=days)
        items = deadline_items(conn, today, until, assignee)
        return {"today": today, "until": until, "total": len(items), "overdue": sum(i["overdue"] for i in items), "items": items[:limit]}


CITY_CENTER = (54.7195, 20.4985)  # центр Калининграда: отсюда считаем объезд, если своя точка старта не задана


def visits_of(conn, day, inspector=None, start_lat=None, start_lon=None):
    """Выезды на день: проверки предписаний и контрольные мероприятия, дома с координатами — в порядке объезда."""
    start_lat = start_lat if start_lat is not None else settings.get_float("START_LAT")
    start_lon = start_lon if start_lon is not None else settings.get_float("START_LON")
    start_default = start_lat is None or start_lon is None
    if start_default:
        start_lat, start_lon = CITY_CENTER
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
    if located:
        res = best_order((start_lat, start_lon), [(x["lat"], x["lon"]) for x in located])
        located, km = [located[i] for i in res["order"]], res["km"]
        if unknown:
            note = f"Без координат: {len(unknown)}. Эти адреса стоят в конце списка и в маршрут не входят."
    elif pts:
        note = "Порядок не оптимизирован: нужны координаты домов и точка старта"
    return {"day": day, "ordered": km is not None, "km_straight": km, "points": located + unknown,
            "start": {"lat": start_lat, "lon": start_lon}, "start_default": start_default, "note": note}


@app.get("/api/visits", summary="Выезды на день и порядок объезда")
def visits(day: Optional[date] = None, inspector: Optional[int] = None, start_lat: Optional[float] = None, start_lon: Optional[float] = None):
    with pool.connection() as conn:
        return visits_of(conn, day or today_of(conn), inspector, start_lat, start_lon)


@app.get("/api/overview", summary="Мой день: счётчики, первые обращения, сроки, выезды, поступления и горячие дома одним запросом")
def overview(assignee: int):
    with pool.connection() as conn:
        today = today_of(conn)
        first_open = conn.execute("""select min(a.received) as d from appeal_state s join appeals a on a.id = s.appeal_id
                                     where a.is_open and a.assignee = %s and s.citizen_status <> 'итоговый ответ'""", [assignee]).fetchone()["d"]
        take = conn.execute(QUEUE_SQL + " where a.is_open and a.assignee = %s order by s.score desc, a.received, a.id limit 5", [assignee]).fetchall()
        dl = deadline_items(conn, today, assignee=assignee)
        trips = visits_of(conn, today, assignee)
        # год назад — тот же день недели, поэтому сдвиг на 364 дня, а не на 365
        start, year = today - timedelta(days=29), timedelta(days=364)
        got = {r["received"]: r["n"] for r in conn.execute(
            """select received, count(*) n from appeals where subject = any(%s)
               and (received between %s and %s or received between %s and %s) group by 1""",
            [list(MINISTRY_TOPICS), start, today, start - year, today - year])}
        days = [{"day": d, "n": got.get(d, 0), "before": got.get(d - year, 0)} for d in (start + timedelta(days=i) for i in range(30))]
        hot = [{k: h[k] for k in ("house_id", "address", "uk_name", "appeals_90d", "applicants_90d", "open")} for h in hot_houses(conn, today, 5)]
        return {"today": today, "counts": {"mine": queue_counts(conn, assignee), "all": queue_counts(conn)},
                "nearest_reply_due": first_open + timedelta(days=types.cfg["reply_days"]) if first_open else None,
                "take_now": queue_rows(conn, take),
                "day": {"visits": len(trips["points"]), "visits_km": trips["km_straight"],
                        "deadlines_overdue": sum(i["date"] < today for i in dl), "deadlines_today": sum(i["date"] == today for i in dl),
                        "deadlines_tomorrow": sum(i["date"] == today + timedelta(days=1) for i in dl),
                        "next_deadline": next((i for i in dl if i["date"] >= today), None)},
                "incoming": {"from": start, "to": today, "total": sum(d["n"] for d in days), "total_before": sum(d["before"] for d in days), "days": days},
                "hot_houses": hot}


def open_by_inspector(conn):
    return {r["id"]: r["open"] for r in conn.execute("""select i.id, count(a.id) as open from inspectors i
                                                       left join appeals a on a.assignee = i.id and a.is_open group by i.id order by i.id""")}


@app.get("/api/load", summary="Нагрузка по специалистам")
def load():
    with pool.connection() as conn:
        today = today_of(conn)
        rows = conn.execute("""select i.id, i.name,
                                      count(a.id) as open, count(a.id) filter (where s.severity >= 2) as urgent,
                                      count(a.id) filter (where s.days_left <= 5) as reply_soon,
                                      count(a.id) filter (where s.knm_date is not null) as knm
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


@app.get("/api/load/suggest", summary="Что передать от перегруженных специалистов и кому. Ничего не меняет")
def load_suggest():
    with pool.connection() as conn:
        open_now = open_by_inspector(conn)
        movable = {}
        # передаём только то, по чему работа не начата; порядок — сначала лёгкие и те, у которых срок дальше
        for r in conn.execute("""select a.id, a.assignee, a.address, a.problem_code, a.subsubject, s.severity, s.days_left
                                 from appeal_state s join appeals a on a.id = s.appeal_id
                                 where a.is_open and s.knm_date is null and s.uk_status = 'нет запроса' and s.citizen_status = 'нет ответа'
                                 order by s.severity, s.days_left desc, a.id"""):
            movable.setdefault(r["assignee"], []).append(r)
        res = plan(open_now, movable)
        moves = [{"appeal_id": m["appeal"]["id"], "from": m["from"], "to": m["to"], "address": m["appeal"]["address"],
                  "problem_label": problem_label(m["appeal"]["problem_code"], m["appeal"]["subsubject"]),
                  "severity": m["appeal"]["severity"], "days_left": m["appeal"]["days_left"]} for m in res["moves"]]
        return {"average_open": round(sum(open_now.values()) / max(1, len(open_now)), 1), "limit": res["limit"], "total": len(moves),
                "from": res["from"], "after": res["after"], "moves": moves}


class Move(BaseModel):
    appeal_id: int
    to: int


class MovesBody(BaseModel):
    moves: list[Move]
    author: Optional[int] = None


@app.post("/api/load/apply", summary="Передать обращения другим специалистам одной операцией")
def load_apply(body: MovesBody):
    with pool.connection() as conn:
        today = today_of(conn)
        ids = [m.appeal_id for m in body.moves]
        appeals = {r["id"]: r for r in conn.execute("select id, house_id from appeals where id = any(%s)", [ids])}
        inspectors = {r["id"] for r in conn.execute("select id from inspectors")}
        # сначала проверяем весь список: передача идёт одной операцией, наполовину она не выполняется
        for m in body.moves:
            if m.appeal_id not in appeals:
                raise HTTPException(404, f"Обращение № {m.appeal_id} не найдено")
            if m.to not in inspectors:
                raise HTTPException(400, f"Специалиста № {m.to} нет")
        if body.author is not None and body.author not in inspectors:
            raise HTTPException(400, f"Специалиста № {body.author} нет")
        for m in body.moves:
            record_event(conn, appeals[m.appeal_id], "assigned", {"inspector": m.to}, body.author, today)
        recompute(conn, ids, today=today, types=types)
        return {"moved": len(body.moves)}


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
