"""Вторая версия сервера: всё из раздела «Вторая версия» в docs/api.md.

Идёт по настоящей базе. Нужные состояния создаются действиями через сервер на временных обращениях;
всё созданное убирает фикстура temp из tests/conftest.py.
"""
import csv
import io
import os
import re
from datetime import date, datetime, timedelta

import pytest

from api.main import pool
from core import intake, settings
from core.intake import MINISTRY_TOPICS

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTRACT = open(os.path.join(ROOT, "docs", "api.md"), encoding="utf-8").read()
DEMO_FILE = os.path.join(ROOT, "data", "demo", "new_appeals_demo.csv")

HOME = "ул. Гайдара, д. 90"                     # дом из реестра, у которого есть УК
NEW_STREET = "ул. Проверочная, д. 7"            # такого дома в реестре нет: для него заводится запись без УК
ROOF = "Уже две недели протекает крыша, в комнате мокрый потолок"
DIRT = "В подъезде не убирают уже месяц"
BILL = "Прошу сделать перерасчёт за октябрь"
UK_PENDING = ("ждём ответ", "ответа нет, срок вышел")


def in_contract(text, uk_name=None):
    """Текст стоит в договоре слово в слово: даты и номера заменены на ДД.ММ и N, как там записано."""
    text = re.sub(r"\d\d\.\d\d", "ДД.ММ", re.sub(r"№ \d+", "№ N", text))
    if uk_name:
        text = text.replace(f"«{uk_name}»", "«НАЗВАНИЕ»")
    return f"«{text}»" in CONTRACT


def ddmm(iso):
    return date.fromisoformat(iso).strftime("%d.%m")


def draft(client, appeal_id, **body):
    r = client.post(f"/api/appeals/{appeal_id}/draft", json=body)
    assert r.status_code == 200, r.text
    return r.json()


def whole_queue(client, **params):
    first = client.get("/api/queue", params={"limit": 200, **params}).json()
    items = first["items"]
    while len(items) < first["total"]:
        items += client.get("/api/queue", params={"limit": 200, "offset": len(items), **params}).json()["items"]
    return items


# --- 1. очередь: счётчики, фильтры, brief

def test_queue_counts_and_new_filters(client, temp):
    meta = client.get("/api/meta").json()["counts"]
    assert client.get("/api/queue", params={"limit": 1}).json()["counts"] == meta and "uk_waiting" in meta
    urgent = whole_queue(client, urgent="true")
    assert len(urgent) == meta["urgent"] > 0 and all(i["severity"] >= 2 for i in urgent)
    soon = whole_queue(client, soon="true")
    assert len(soon) == meta["reply_soon"] + meta["reply_overdue"] > 0 and all(i["days_left"] <= 5 for i in soon)
    assert client.get("/api/queue", params={"urgent": "false", "soon": "false", "uk_waiting": "false", "limit": 1}).json()["total"] == meta["open"]
    # сочетаются со старыми фильтрами и между собой
    mine = client.get("/api/queue", params={"assignee": 1, "limit": 1}).json()["counts"]
    assert client.get("/api/queue", params={"assignee": 1, "urgent": "true", "limit": 1}).json()["total"] == mine["urgent"]
    both = whole_queue(client, assignee=1, urgent="true", soon="true")
    assert all(i["assignee"] == 1 and i["severity"] >= 2 and i["days_left"] <= 5 for i in both)
    assert {i["id"] for i in both} == {i["id"] for i in urgent if i["assignee"] == 1} & {i["id"] for i in soon}
    assert all(i["severity"] == 3 for i in whole_queue(client, urgent="true", severity=3))

    # «ждём УК»: в счётчике только «ждём ответ», в фильтре ещё и просроченные запросы
    waiting = len(whole_queue(client, uk_waiting="true"))
    aid = temp.new(ROOF, HOME)["id"]
    temp.event(aid, "uk_request_sent", body="запрос")
    now = client.get("/api/meta").json()["counts"]
    assert now["uk_waiting"] == meta["uk_waiting"] + 1 and now["uk_overdue"] == meta["uk_overdue"]
    assert client.get("/api/queue", params={"assignee": 1, "limit": 1}).json()["counts"]["uk_waiting"] == mine["uk_waiting"] + 1
    rows = whole_queue(client, uk_waiting="true")
    assert len(rows) == waiting + 1 and aid in [i["id"] for i in rows] and all(i["uk_status"] in UK_PENDING for i in rows)
    temp.overdue(aid)
    now = client.get("/api/meta").json()["counts"]
    assert now["uk_waiting"] == meta["uk_waiting"] and now["uk_overdue"] == meta["uk_overdue"] + 1
    assert aid in [i["id"] for i in whole_queue(client, uk_waiting="true")]


def quiet_house(conn):
    """Дом с УК, по которому к тяжести нечего добавить: за 90 дней не писали, предписаний нет, рейтинг УК не низкий."""
    return conn.execute("""select h.id, h.address from houses h join companies c on c.inn = h.uk_inn
                           where h.municipality = '27701000' and h.houseguid is not null and coalesce(c.rating_score, 100) >= 41
                             and not exists (select 1 from appeals a where a.house_id = h.id and a.received >= (select value from meta where key = 'today')::date - 90)
                             and not exists (select 1 from prescriptions p where p.house_id = h.id)
                           order by h.id limit 1""").fetchone()


def test_brief_in_real_queue(client):
    """В каждой строке очереди есть brief; причина — вторая из reasons, а если она одна — первая."""
    items = whole_queue(client)
    assert items
    for i in items:
        b = i["brief"]
        assert set(b) == {"kind", "text"} and b["kind"] in ("state", "flag", "reason") and b["text"], i["id"]
        if b["kind"] == "reason":
            assert b["text"] == i["reasons"][min(1, len(i["reasons"]) - 1)]["text"]
            assert i["house_id"] and i["uk"] and i["uk_status"] == "нет запроса" and not i["knm_date"]
        else:
            assert in_contract(b["text"]), b["text"]
        if not i["knm_date"] and i["uk_status"] == "нет запроса":
            if not i["house_id"]:
                assert b == {"kind": "flag", "text": "Номер дома не указан"}
            elif not i["uk"]:
                assert b == {"kind": "flag", "text": "Управляющая компания не найдена"}


def test_brief_every_rule(client, temp):
    today = client.get("/api/meta").json()["today"]
    seen = []

    def brief(appeal_id):
        b = temp.row(appeal_id)["brief"]
        seen.append(b["text"])
        return b

    first = temp.new(ROOF, HOME)
    aid, house_id = first["id"], first["house"]["id"]
    row = temp.row(aid)
    assert row["brief"] == {"kind": "reason", "text": row["reasons"][min(1, len(row["reasons"]) - 1)]["text"]}     # 9: вторая причина, если она есть
    with pool.connection() as conn:
        quiet = quiet_house(conn)
    lone = temp.new(BILL, quiet["address"], house_id=quiet["id"])["id"]
    row = temp.row(lone)
    assert len(row["reasons"]) == 1 and row["brief"] == {"kind": "reason", "text": row["reasons"][0]["text"]}      # 9: причина одна

    temp.event(aid, "uk_request_sent", body="запрос")
    due = temp.row(aid)["uk_due"]
    assert brief(aid) == {"kind": "state", "text": f"Запрос в УК отправлен {ddmm(today)} · ждём до {ddmm(due)}"}   # 3
    second, other = temp.new(ROOF, HOME)["id"], temp.new(DIRT, HOME)["id"]
    assert brief(second) == {"kind": "flag", "text": "По дому уже отправлен запрос в УК"}                         # 8
    assert temp.row(other)["brief"]["kind"] == "reason"                                                            # проблема другая
    temp.overdue(aid, sent_days_ago=10, due_days_ago=5)
    row = temp.row(aid)
    assert row["uk_status"] == "ответа нет, срок вышел" and date.fromisoformat(row["uk_due"]) == date.fromisoformat(today) - timedelta(days=5)
    assert brief(aid) == {"kind": "state", "text": f"УК не ответила в срок (до {ddmm(row['uk_due'])})"}            # 2
    assert temp.row(second)["brief"]["text"] == "По дому уже отправлен запрос в УК"                               # просроченный запрос — тоже запрос
    temp.event(aid, "knm_planned", date="2026-11-25")
    assert brief(aid) == {"kind": "state", "text": "Проверка назначена на 25.11"}                                  # 1: важнее статуса УК

    temp.event(second, "uk_request_sent", body="запрос")
    assert temp.row(second)["brief"]["text"].startswith(f"Запрос в УК отправлен {ddmm(today)}")                    # свой запрос важнее чужого
    temp.event(second, "uk_answered", fixed=False, note="работы не начаты")
    assert brief(second) == {"kind": "state", "text": "УК ответила: не устранено"}                                 # 4
    temp.event(second, "uk_answered", fixed=True)
    assert brief(second) == {"kind": "state", "text": "УК ответила: устранено"}                                    # 4
    temp.event(other, "uk_letter_sent", body="письмо")
    assert brief(other) == {"kind": "state", "text": "В УК направлено информационное письмо"}                      # 5

    no_house = temp.new(DIRT)
    assert no_house["house"] is None and brief(no_house["id"]) == {"kind": "flag", "text": "Номер дома не указан"}  # 6
    no_uk = temp.new(DIRT, NEW_STREET)
    assert no_uk["house"]["uk"] is None and brief(no_uk["id"]) == {"kind": "flag", "text": "Управляющая компания не найдена"}  # 7
    temp.event(no_uk["id"], "knm_planned", date="2026-11-26")
    assert brief(no_uk["id"])["text"] == "Проверка назначена на 26.11"

    assert all(in_contract(t) for t in seen), [t for t in seen if not in_contract(t)]
    # та же строка — в карточке дома
    opened = {r["id"]: r for r in client.get(f"/api/houses/{house_id}").json()["open_appeals"]}
    assert opened[aid]["brief"] == {"kind": "state", "text": "Проверка назначена на 25.11"}
    assert all("brief" in r for r in opened.values())


# --- 2. карточка: related_open, next_step, подсказки, черновик

def test_card_related_open_next_step_and_hints(client, temp):
    steps = []

    def step(card):
        steps.append(card["next_step"])
        return card["next_step"]

    first = temp.new(ROOF, HOME)
    aid, uk = first["id"], first["house"]["uk"]
    s = step(first)                                                                                                # 7
    name = re.fullmatch(r"Запросить управляющую компанию «(.+)»", s["title"]).group(1)
    assert s["code"] == "uk_request" and s["why"] == "Письмо готово: без имени и телефона заявителя. Ответ — три рабочих дня."
    assert not re.search(r"[«»\"]", name) and not re.match(r"(ООО|АО|ОАО|ЗАО|МУП|МП)\s", name) and all(w in uk["name"] for w in name.split())
    assert in_contract(s["title"], name)
    assert aid not in [o["id"] for o in first["related_open"]]

    d = temp.event(aid, "uk_request_sent", body="запрос")
    due = d["state"]["uk_due"]
    assert step(d) == {"code": "uk_answered", "title": "Отметить ответ управляющей компании",
                       "why": f"Запрос отправлен, срок ответа — до {ddmm(due)}."}                                  # 2

    second, other = temp.new(ROOF, HOME), temp.new(DIRT, HOME)
    rel = {o["id"]: o for o in temp.card(second["id"])["related_open"]}
    assert set(rel[aid]) == {"id", "received", "problem", "same_problem", "assignee", "severity", "days_left",
                             "uk_status", "uk_due", "citizen_status", "knm_date"}
    assert rel[aid] | {"received": None} == {"id": aid, "received": None, "problem": {"code": "roof_leak", "label": "Протечка кровли"},
                                             "same_problem": True, "assignee": 1, "severity": 3, "days_left": 30, "uk_status": "ждём ответ",
                                             "uk_due": due, "citizen_status": "нет ответа", "knm_date": None}
    assert rel[other["id"]]["same_problem"] is False
    assert step(second) == {"code": "citizen_answer", "title": "Ответить заявителю",
                            "why": f"По дому уже отправлен запрос в УК по такой же проблеме (обращение № {aid}): второй запрос не нужен."}  # 6
    assert second["hints"][0] == {"code": "house_request_pending",
                                  "text": f"По этому дому уже отправлен запрос в УК по такой же проблеме (обращение № {aid}, ждём ответ до {ddmm(due)}). "
                                          "Второй запрос не нужен: ответ подойдёт и для этого обращения."}
    assert in_contract(second["hints"][0]["text"])
    # другая проблема в том же доме: запрос нужен свой, подсказки нет
    assert other["next_step"]["code"] == "uk_request" and "house_request_pending" not in [h["code"] for h in other["hints"]]
    assert {o["id"]: o["same_problem"] for o in other["related_open"]}[aid] is False
    # от большего балла к меньшему
    scores = {r["id"]: r["score"] for r in client.get(f"/api/houses/{first['house']['id']}").json()["open_appeals"]}
    order = [scores[o["id"]] for o in temp.card(other["id"])["related_open"]]
    assert order == sorted(order, reverse=True) and len(order) >= 2

    temp.overdue(aid)
    c = temp.card(aid)
    assert step(c) == {"code": "knm_planned", "title": "Назначить проверку",
                       "why": f"УК не ответила на запрос в срок (до {ddmm(c['state']['uk_due'])})."}                # 3
    assert temp.card(second["id"])["next_step"]["code"] == "citizen_answer"                                        # просроченный запрос — тоже запрос

    c = temp.event(aid, "knm_planned", date="2026-11-25")
    assert step(c) == {"code": "citizen_answer", "title": "Ответить заявителю",
                       "why": f"Срок ответа — до {ddmm(c['state']['reply_due'])}."}                                 # 8: проверка уже назначена
    c = temp.card(second["id"])
    assert [h["code"] for h in c["hints"]][:2] == ["house_request_pending", "house_knm_planned"]
    assert c["hints"][1] == {"code": "house_knm_planned", "text": f"По этому дому назначена проверка на 25.11 (обращение № {aid}). Заявителю можно сообщить её дату.",
                             "suggest": {"draft": "citizen_answer", "citizen_kind": "knm_planned"}}
    assert in_contract(c["hints"][1]["text"])
    letter = draft(client, second["id"], kind="citizen_answer", citizen_kind="knm_planned")
    assert "мероприятие на 25.11.2026" in letter["body"] and letter["to_inn"] is None
    # проверок по дому две — берётся самая ранняя; своя проверка важнее любой чужой
    temp.event(other["id"], "knm_planned", date="2026-11-20")
    c = temp.card(second["id"])
    assert c["hints"][1]["text"].startswith(f"По этому дому назначена проверка на 20.11 (обращение № {other['id']})")
    assert "мероприятие на 20.11.2026" in draft(client, second["id"], kind="citizen_answer", citizen_kind="knm_planned")["body"]
    c = temp.event(second["id"], "knm_planned", date="2026-12-01")
    assert "house_knm_planned" not in [h["code"] for h in c["hints"]]
    assert "мероприятие на 01.12.2026" in draft(client, second["id"], kind="citizen_answer", citizen_kind="knm_planned")["body"]

    third = temp.new(BILL, HOME)["id"]
    temp.event(third, "uk_request_sent", body="запрос")
    c = temp.event(third, "uk_answered", fixed=False)
    assert step(c) == {"code": "knm_planned", "title": "Назначить проверку", "why": "УК сообщила, что нарушение не устранено."}  # 4
    c = temp.event(third, "uk_answered", fixed=True)
    assert step(c) == {"code": "citizen_answer", "title": "Ответить заявителю", "why": f"Срок ответа — до {ddmm(c['state']['reply_due'])}."}  # 8
    c = temp.event(third, "citizen_answered", final=False, kind="uk_letter_sent")
    assert c["next_step"]["code"] == "citizen_answer"                                                              # промежуточный ответ шага не меняет
    c = temp.event(third, "citizen_answered", final=True)
    assert step(c) == {"code": "closed", "title": "Закрыть обращение", "why": "Итоговый ответ заявителю отправлен."}  # 1
    c = temp.event(third, "closed", result="устранено")
    assert c["is_open"] is False and c["next_step"] is None and "related_open" in c
    assert temp.event(third, "reopened")["next_step"]["code"] == "closed"
    # итоговый ответ важнее всего остального, даже когда ответ УК ещё ждут
    fourth = temp.new(DIRT, HOME)["id"]
    temp.event(fourth, "uk_request_sent", body="запрос")
    assert temp.event(fourth, "citizen_answered", final=True)["next_step"]["code"] == "closed"

    no_uk = temp.new(DIRT, NEW_STREET)
    assert no_uk["house"]["uk"] is None
    assert step(no_uk) == {"code": "choose_uk", "title": "Выбрать управляющую компанию",
                           "why": "В реестре лицензий управляющая компания дома не найдена."}                       # 5
    no_house = temp.new(DIRT)
    assert no_house["house"] is None and no_house["related_open"] == [] and no_house["next_step"]["code"] == "choose_uk"

    for s in steps:
        assert set(s) == {"code", "title", "why"} and in_contract(s["why"]) and in_contract(s["title"], name), s

    # to_inn в черновике: ИНН получателя или null
    assert draft(client, aid, kind="uk_request")["to_inn"] == uk["inn"] and draft(client, aid, kind="info_letter")["to_inn"] == uk["inn"]
    assert draft(client, aid, kind="citizen_answer", citizen_kind="uk_letter_sent")["to_inn"] is None
    assert draft(client, no_uk["id"], kind="uk_request")["to_inn"] is None
    chosen = draft(client, no_uk["id"], kind="uk_request", uk_inn=uk["inn"])
    assert chosen["to_inn"] == uk["inn"] and chosen["to_name"] == uk["name"]


def test_same_problem_for_appeals_without_own_type(client, temp):
    """У обращений с типом «по теме» (code = topic) одинаковой проблемой считается одинаковая тема."""
    text = "Не могу дозвониться до диспетчера"
    a, b, c = temp.new(text, HOME, topic="Диспетчерская"), temp.new(text, HOME, topic="Диспетчерская"), temp.new(text, HOME, topic="Домофон")
    assert a["problem"]["code"] == "topic"
    temp.event(b["id"], "uk_request_sent", body="запрос")
    temp.event(c["id"], "uk_request_sent", body="запрос")
    card = temp.card(a["id"])
    rel = {o["id"]: o for o in card["related_open"]}
    assert rel[b["id"]]["same_problem"] is True and rel[c["id"]]["same_problem"] is False
    assert rel[c["id"]]["problem"] == {"code": "topic", "label": "Домофон"}
    assert card["next_step"]["why"].startswith(f"По дому уже отправлен запрос в УК по такой же проблеме (обращение № {b['id']})")
    assert temp.row(a["id"])["brief"] == {"kind": "flag", "text": "По дому уже отправлен запрос в УК"}


# --- 3. обзор дня

def test_overview(client):
    assert client.get("/api/overview").status_code == 422
    o = client.get("/api/overview", params={"assignee": 1}).json()
    meta = client.get("/api/meta").json()
    q = client.get("/api/queue", params={"assignee": 1, "limit": 200}).json()
    today = date.fromisoformat(o["today"])
    assert set(o) == {"today", "counts", "nearest_reply_due", "take_now", "day", "incoming", "hot_houses"}
    assert o["today"] == meta["today"] and o["counts"] == {"mine": q["counts"], "all": meta["counts"]}
    assert o["take_now"] == q["items"][:5] and len(o["take_now"]) == 5 and all("brief" in i for i in o["take_now"])
    assert o["nearest_reply_due"] == min(i["reply_due"] for i in q["items"] if i["citizen_status"] != "итоговый ответ")

    day = o["day"]
    visits = client.get("/api/visits", params={"inspector": 1}).json()
    deadlines = client.get("/api/deadlines", params={"assignee": 1, "days": 3650, "limit": 5000}).json()["items"]
    assert set(day) == {"visits", "visits_km", "deadlines_overdue", "deadlines_today", "deadlines_tomorrow", "next_deadline"}
    assert day["visits"] == len(visits["points"]) and day["visits_km"] == visits["km_straight"]
    assert day["deadlines_overdue"] == sum(i["days"] < 0 for i in deadlines)
    assert day["deadlines_today"] == sum(i["days"] == 0 for i in deadlines) and day["deadlines_tomorrow"] == sum(i["days"] == 1 for i in deadlines)
    ahead = [i for i in deadlines if i["days"] >= 0]
    assert day["next_deadline"] in ahead and day["next_deadline"]["date"] == min(i["date"] for i in ahead)

    inc = o["incoming"]
    assert inc["from"] == (today - timedelta(days=29)).isoformat() and inc["to"] == o["today"]
    assert [d["day"] for d in inc["days"]] == [(today - timedelta(days=29 - k)).isoformat() for k in range(30)]
    assert inc["total"] == sum(d["n"] for d in inc["days"]) > 0 and inc["total_before"] == sum(d["before"] for d in inc["days"]) > 0
    with pool.connection() as conn:
        def on(d):
            return conn.execute("select count(*) n from appeals where received = %s and subject = any(%s)", [d, list(MINISTRY_TOPICS)]).fetchone()["n"]
        for d in inc["days"][::7] + inc["days"][-1:]:
            this, before = date.fromisoformat(d["day"]), date.fromisoformat(d["day"]) - timedelta(days=364)
            assert before.weekday() == this.weekday() and d["n"] == on(this) and d["before"] == on(before), d

    hot = client.get("/api/houses/hot", params={"limit": 5}).json()
    keys = ("house_id", "address", "uk_name", "appeals_90d", "applicants_90d", "open")
    assert len(hot) == 5 and o["hot_houses"] == [{k: h[k] for k in keys} for h in hot]

    # специалист без обращений и выездов: пустые списки и null, а не ошибка
    nobody = client.get("/api/overview", params={"assignee": 999}).json()
    assert nobody["counts"]["mine"]["open"] == 0 and nobody["counts"]["all"] == meta["counts"] and nobody["take_now"] == []
    assert nobody["nearest_reply_due"] is None
    assert nobody["day"] == {"visits": 0, "visits_km": None, "deadlines_overdue": 0, "deadlines_today": 0, "deadlines_tomorrow": 0, "next_deadline": None}
    assert nobody["incoming"] == inc and nobody["hot_houses"] == o["hot_houses"]


def test_overview_nearest_reply_due_skips_final_answers(client, temp):
    """Ближайший срок ответа считается только по обращениям без итогового ответа."""
    before = client.get("/api/overview", params={"assignee": 20}).json()["nearest_reply_due"]
    aid = temp.new(DIRT, HOME, assignee=20)["id"]
    with pool.connection() as conn:   # обращение старше всех открытых: его срок ответа давно прошёл, и он ближайший
        conn.execute("update appeals set received = '2026-08-01' where id = %s", [aid])
    assert client.get("/api/overview", params={"assignee": 20}).json()["nearest_reply_due"] == "2026-08-31" < before
    temp.event(aid, "citizen_answered", final=True)
    assert client.get("/api/overview", params={"assignee": 20}).json()["nearest_reply_due"] == before


# --- 4. горячие дома

def test_hot_houses(client):
    rows = client.get("/api/houses/hot").json()
    assert len(rows) == 30
    assert set(rows[0]) == {"house_id", "address", "territory", "uk_inn", "uk_name", "appeals_90d", "applicants_90d", "open", "last_received"}
    order = [(-r["applicants_90d"], -r["appeals_90d"], r["house_id"]) for r in rows]
    assert order == sorted(order)
    assert client.get("/api/houses/hot", params={"limit": 1}).json() == rows[:1]
    assert client.get("/api/houses/hot", params={"limit": 100}).json()[:30] == rows
    assert len(client.get("/api/houses/hot", params={"limit": 100}).json()) == 100
    assert [client.get("/api/houses/hot", params={"limit": n}).status_code for n in (0, 101, -5)] == [422, 422, 422]
    # сверка с карточкой дома: те же 90 дней и те же числа
    top = rows[0]
    h = client.get(f"/api/houses/{top['house_id']}").json()
    assert (h["address"], h["territory"], (h["uk"] or {}).get("inn"), (h["uk"] or {}).get("name")) == (top["address"], top["territory"], top["uk_inn"], top["uk_name"])
    assert (h["stats"]["appeals_90d"], h["stats"]["applicants_90d"], len(h["open_appeals"])) == (top["appeals_90d"], top["applicants_90d"], top["open"])
    assert top["last_received"] == max(t["date"] for t in h["timeline"] if t["kind"] == "обращение")


# --- 5. поиск

def test_search(client):
    empty = {"appeals": [], "houses": [], "companies": []}
    assert client.get("/api/search").json() == empty
    for q in ("", " ", "к", " 7 "):
        assert client.get("/api/search", params={"q": q}).json() == empty, q

    queue = whole_queue(client)
    row = next(i for i in queue if re.fullmatch(r"ул\. [А-Яа-яё]+, д\. \d{2,}", i["address"] or ""))
    street, number = re.fullmatch(r"ул\. (\S+), д\. (\d+)", row["address"]).groups()
    q = f"{street.lower()} {number}"
    r = client.get("/api/search", params={"q": q}).json()
    assert set(r) == {"appeals", "houses", "companies"} and all(len(v) <= 6 for v in r.values())
    assert [a["id"] for a in r["appeals"]] == [i["id"] for i in queue if street.lower() in (i["address"] or "").lower() and number in i["address"]][:6]
    assert {"id": row["id"], "address": row["address"], "problem_label": row["problem"]["label"], "is_open": True, "received": row["received"]} in r["appeals"]
    assert client.get("/api/search", params={"q": f" {street.upper()},{number} "}).json() == r                 # регистр, запятые и пробелы не важны
    assert r["houses"] == client.get("/api/houses", params={"search": q, "limit": 6}).json() != []
    assert r["companies"] == client.get("/api/companies", params={"search": q, "limit": 6}).json()
    # совпадений много: шесть первых по баллу, как в очереди
    many = client.get("/api/search", params={"q": "ул"}).json()
    assert [a["id"] for a in many["appeals"]] == [i["id"] for i in queue if "ул" in (i["address"] or "").lower()][:6]
    assert len(many["houses"]) == 6 and many["houses"] == client.get("/api/houses", params={"search": "ул", "limit": 6}).json()
    uk = client.get("/api/search", params={"q": "уют"}).json()
    assert uk["companies"] == client.get("/api/companies", params={"search": "уют", "limit": 6}).json() != []

    # только цифры: обращение с таким номером и те, чей номер с него начинается; закрытые тоже
    exact = client.get("/api/search", params={"q": str(row["id"])}).json()
    assert exact["appeals"][0]["id"] == row["id"]
    prefix = str(row["id"])[:-1]
    ids = [a["id"] for a in client.get("/api/search", params={"q": prefix}).json()["appeals"]]
    assert ids[0] == int(prefix) and len(ids) == 6 and ids == sorted(ids) and all(str(i).startswith(prefix) for i in ids)
    assert any(not a["is_open"] for a in client.get("/api/search", params={"q": "10"}).json()["appeals"])
    # цифры ищут и дома по номеру, и компании по началу ИНН
    inn = next(i["uk"]["inn"] for i in queue if i["uk"])[:4]
    by_inn = client.get("/api/search", params={"q": inn}).json()
    assert by_inn["companies"] and by_inn["companies"] == client.get("/api/companies", params={"search": inn, "limit": 6}).json()
    assert all(c["inn"].startswith(inn) or inn in c["name"] for c in by_inn["companies"])
    assert client.get("/api/search", params={"q": number}).json()["houses"] == client.get("/api/houses", params={"search": number, "limit": 6}).json()
    assert client.get("/api/search", params={"q": "9" * 30}).json() == empty


# --- 6. выезды: точка старта по умолчанию

def test_visits_default_start(client):
    if settings.get_float("START_LAT") is not None and settings.get_float("START_LON") is not None:
        pytest.skip("в настройках задана своя точка старта")
    v = client.get("/api/visits", params={"inspector": 1}).json()
    assert v["start"] == {"lat": 54.7195, "lon": 20.4985} and v["start_default"] is True
    assert [p for p in v["points"] if p["lat"] is not None] and v["ordered"] is True and v["km_straight"] > 0
    own = client.get("/api/visits", params={"inspector": 1, "start_lat": 54.71, "start_lon": 20.51}).json()
    assert own["start"] == {"lat": 54.71, "lon": 20.51} and own["start_default"] is False and own["ordered"] is True
    assert sorted(p["house_id"] for p in own["points"]) == sorted(p["house_id"] for p in v["points"])
    half = client.get("/api/visits", params={"inspector": 1, "start_lat": 54.71}).json()       # половина точки — не точка
    assert half["start"] == v["start"] and half["start_default"] is True
    free_day = client.get("/api/visits", params={"inspector": 1, "day": "2020-01-01"}).json()
    assert free_day["points"] == [] and free_day["ordered"] is False and free_day["km_straight"] is None and free_day["start_default"] is True


# --- 7. нагрузка: knm, предложение и передача

def check_suggestion(s, opens):
    """Предложение сходится с правилом из договора, если пересчитать его по числу открытых у каждого."""
    limit = -(-115 * sum(opens.values()) // (100 * len(opens)))
    over = sorted((i for i in opens if opens[i] > limit), key=lambda i: (-opens[i], i))
    assert s["limit"] == limit and s["total"] == len(s["moves"]) and s["average_open"] == round(sum(opens.values()) / len(opens), 1)
    assert s["from"] == [i for i in over if any(m["from"] == i for m in s["moves"])]
    assert [m["from"] for m in s["moves"]] == [i for i in over for m in s["moves"] if m["from"] == i]   # по очереди, от самого загруженного
    now = dict(opens)
    for m in s["moves"]:
        assert set(m) == {"appeal_id", "from", "to", "address", "problem_label", "severity", "days_left"}
        assert m["to"] == min((i for i in now if i not in over), key=lambda i: (now[i], i))
        now[m["from"]] -= 1
        now[m["to"]] += 1
    assert s["after"] == {"min": min(now.values()), "max": max(now.values())}
    for i in s["from"]:
        taken = [(m["severity"], -m["days_left"], m["appeal_id"]) for m in s["moves"] if m["from"] == i]
        assert taken == sorted(taken) and len(taken) <= opens[i] - limit
    return now


def test_load_suggest_and_apply(client, temp):
    def opens():
        return {i["id"]: i["open"] for i in client.get("/api/load").json()["inspectors"]}

    load = client.get("/api/load").json()
    assert all(i["knm"] == 0 or i["knm"] > 0 for i in load["inspectors"])
    start = opens()
    s = client.get("/api/load/suggest").json()
    assert set(s) == {"average_open", "limit", "total", "from", "after", "moves"} and s["total"] > 0
    after = check_suggestion(s, start)
    assert all(after[i] == s["limit"] for i in s["from"])              # у каждого перегруженного остаётся ровно limit
    assert client.get("/api/load/suggest").json() == s and client.get("/api/load").json() == load      # запрос ничего не меняет

    # начатую работу не передают: проверка назначена, запрос в УК отправлен, заявителю уже отвечали
    donor = s["from"][0]
    fresh, checked, asked, answered = (temp.new(BILL, HOME, assignee=donor)["id"] for _ in range(4))
    temp.event(checked, "knm_planned", date="2026-11-25")
    temp.event(asked, "uk_request_sent", body="запрос")
    temp.event(answered, "citizen_answered", final=False, kind="uk_letter_sent")
    busy = client.get("/api/load").json()
    assert {i["id"]: i["knm"] for i in busy["inspectors"]}[donor] == {i["id"]: i["knm"] for i in load["inspectors"]}[donor] + 1
    s = client.get("/api/load/suggest").json()
    check_suggestion(s, opens())
    moving = {m["appeal_id"]: m for m in s["moves"]}
    assert fresh in moving and not {checked, asked, answered} & set(moving)
    assert moving[fresh] | {"to": None} == {"appeal_id": fresh, "from": donor, "to": None, "address": HOME, "problem_label": "Начисления и оплата", "severity": 0, "days_left": 30}

    # передача: одной операцией, с ошибкой в списке не меняется ничего
    moves = [{"appeal_id": m["appeal_id"], "to": m["to"]} for m in s["moves"]]
    assert client.post("/api/load/apply", json={"moves": moves + [{"appeal_id": 10 ** 9, "to": 1}], "author": 1}).status_code == 404
    assert client.post("/api/load/apply", json={"moves": moves + [{"appeal_id": fresh, "to": 999}], "author": 1}).status_code == 400
    assert client.get("/api/load").json() == busy
    with pool.connection() as conn:
        owners = {r["id"]: r["assignee"] for r in conn.execute("select id, assignee from appeals where id = any(%s)", [list(moving)])}
        last_event = conn.execute("select coalesce(max(id), 0) n from events").fetchone()["n"]
    try:
        assert client.post("/api/load/apply", json={"moves": moves, "author": 1}).json() == {"moved": s["total"]}
        now = opens()
        assert {"min": min(now.values()), "max": max(now.values())} == s["after"]
        for m in s["moves"][:3] + [moving[fresh]]:
            card = temp.card(m["appeal_id"])
            assert card["assignee"] == m["to"] and card["events"][-1]["type"] == "assigned"
            assert card["events"][-1]["payload"] == {"inspector": m["to"]} and card["events"][-1]["author"] == 1
        again = client.get("/api/load/suggest").json()
        assert again["total"] == 0 and again["moves"] == [] and again["from"] == [] and again["after"] == s["after"]
    finally:
        with pool.connection() as conn:   # настоящие обращения возвращаем прежним специалистам, действия передачи убираем
            for appeal_id, owner in owners.items():
                conn.execute("update appeals set assignee = %s where id = %s", [owner, appeal_id])
            conn.execute("delete from events where id > %s and type = 'assigned' and appeal_id = any(%s)", [last_event, list(owners)])
    assert client.get("/api/load").json() == busy
    assert client.post("/api/load/apply", json={"moves": []}).json() == {"moved": 0}


# --- 8. загрузка файлом

def table(header, rows, sep=",", encoding="utf-8"):
    out = io.StringIO()
    w = csv.writer(out, delimiter=sep)
    w.writerow(header)
    w.writerows(rows)
    return out.getvalue().encode(encoding)


def test_import_csv_windows_1251_with_duplicates(client, temp):
    today = client.get("/api/meta").json()["today"]
    mkd, mark = "Многоквартирные дома", "Проверка загрузки файлом: "
    t = {n: mark + s for n, s in {1: "в подъезде не убирают уже месяц.", 4: "протекала крыша над пятым этажом.", 5: "во дворе сломаны качели.",
                                  6: "батареи холодные вторую неделю.", 7: "прошу сделать перерасчёт за октябрь.", 8: "не работает лифт в первом подъезде."}.items()}
    header = [" Description ", "ADDRESS", "Appeal_Date", "Subject", "SubSubject", "municipality", "Applicant Name", "answer", "gender_estimate"]
    rows = [
        [t[1], HOME + ", кв. 7", "2026-11-16", mkd, "Уборка", "27701000", "Проверкин Пётр Петрович", "", "male"],
        [f"  {t[1]} ", HOME + ", кв. 7", "2026-11-16", mkd, "Уборка", "27701000", "Проверкин Пётр Петрович", "", "male"],     # та же строка ещё раз
        ["", HOME, "2026-11-16", mkd, "Уборка", "27701000", "Проверкин Пётр Петрович", "", ""],                                 # без текста
        [t[4], HOME, "2026-11-15", mkd, "Кровля", "27701000", "Проверкина Анна Петровна", "Кровля отремонтирована.", ""],       # есть ответ
        [t[5], HOME, "2026-11-15", "Благоустройство", "Иное", "27701000", "Проверкина Анна Петровна", "", ""],                  # тема не жилищного надзора
        [t[6], "ул. Суздальская", "2027-01-01", "Теплоснабжение", "Другое", "27701000", "", "", ""],                            # дата из будущего, дома нет
        [t[7], NEW_STREET, "", "Плата за ЖКУ", "", "", "", "", ""],                                                             # без даты, темы и муниципалитета
        [t[8], "Гайдара 90", "15.11.2026", mkd, "Лифт", "27701000", "", "", ""],
    ]
    data = table(header, rows, sep=";", encoding="cp1251")
    with pytest.raises(UnicodeDecodeError):
        data.decode("utf-8")
    load = {i["id"]: i["open"] for i in client.get("/api/load").json()["inspectors"]}
    home = client.get("/api/houses", params={"search": "Гайдара 90", "limit": 1}).json()[0]
    holders = [r["assignee"] for r in client.get(f"/api/houses/{home['id']}").json()["open_appeals"]]
    expected_owner = max(set(holders), key=lambda i: (holders.count(i), -i)) if holders else min(load, key=lambda i: (load[i], i))

    r = temp.upload("new.CSV", data, t.values())
    assert r.status_code == 200, r.text
    res = r.json()
    assert {k: v for k, v in res.items() if k != "top"} == {"rows": 8, "added": 6, "opened": 4, "history": 2, "duplicates": 1, "no_text": 1, "no_house": 2}
    ids = {n: temp.find(text) for n, text in t.items()}
    assert all(len(v) == 1 for v in ids.values())
    ids = {n: v[0] for n, v in ids.items()}
    top = res["top"]
    assert {i["id"] for i in top} == {ids[1], ids[6], ids[7], ids[8]} and all("brief" in i for i in top)
    assert [i["score"] for i in top] == sorted((i["score"] for i in top), reverse=True)
    briefs = {i["id"]: i["brief"] for i in top}
    assert briefs[ids[6]] == {"kind": "flag", "text": "Номер дома не указан"} and briefs[ids[7]] == {"kind": "flag", "text": "Управляющая компания не найдена"}

    c = temp.card(ids[1])
    assert (c["address"], c["apartment"], c["received"], c["source"], c["subject"], c["topic"], c["applicant"]) == \
           (HOME, "7", "2026-11-16", "ПОС", mkd, "Уборка", "Проверкин Пётр Петрович")
    assert c["is_open"] and c["problem"]["code"] == "cleaning" and c["problem"]["determined_by"] == "правила" and c["state"] and c["next_step"]
    assert c["house"]["id"] == home["id"] and c["assignee"] == expected_owner
    assert temp.row(ids[1])["id"] == ids[1]                                              # стоит в очереди
    lift = temp.card(ids[8])                                                             # адрес набран от руки, дата — ДД.ММ.ГГГГ
    assert lift["house"]["id"] == home["id"] and lift["received"] == "2026-11-15" and lift["assignee"] == c["assignee"]   # дом уже ведёт этот специалист
    heat = temp.card(ids[6])
    assert heat["house"] is None and heat["received"] == today and heat["is_open"] and heat["assignee"] in load
    bill = temp.card(ids[7])
    assert bill["received"] == today and bill["house"]["address"] == NEW_STREET and bill["house"]["uk"] is None
    assert bill["topic"] == bill["problem"]["label"] == "Начисления и оплата" and bill["subject"] == "Плата за ЖКУ"
    for n in (4, 5):                                                                     # история дома: закрыто, в очереди и у специалиста его нет
        old = temp.card(ids[n])
        assert old["is_open"] is False and old["state"] is None and old["next_step"] is None and old["assignee"] is None and old["house"]["id"] == home["id"]
    assert temp.card(ids[4])["answer"] == "Кровля отремонтирована."
    assert ids[4] in [x.get("appeal_id") for x in client.get(f"/api/houses/{home['id']}").json()["timeline"]]
    with pool.connection() as conn:
        jobs = [r["appeal_id"] for r in conn.execute("select appeal_id from jobs where appeal_id = any(%s) and kind = 'analyze'", [list(ids.values())])]
        houses = conn.execute("select municipality, houseguid from houses where address = %s", [NEW_STREET]).fetchall()
        assert conn.execute("select count(*) n from houses where address = 'ул. Суздальская'").fetchone()["n"] == 0      # дом без номера не заводится
    assert sorted(jobs) == sorted([ids[1], ids[6], ids[7], ids[8]]) and houses == [{"municipality": "27701000", "houseguid": None}]

    # тот же файл второй раз: всё уже есть
    again = temp.upload("new.csv", data).json()
    assert again == {"rows": 8, "added": 0, "opened": 0, "history": 0, "duplicates": 7, "no_text": 1, "no_house": 0, "top": []}


def test_import_demo_file(client, temp):
    """Файл-пример из договора: 12 выдуманных обращений на настоящие адреса."""
    data = open(DEMO_FILE, "rb").read()
    rows = list(csv.DictReader(io.StringIO(data.decode("utf-8"))))
    texts = [r["description"] for r in rows]
    assert 10 <= len(rows) <= 12 and set(rows[0]) == set(intake.COLUMNS)
    assert {r["appeal_date"] for r in rows} == {"2026-11-16", "2026-11-17"} and all(r["subject"] in MINISTRY_TOPICS and not r["answer"] for r in rows)
    with pool.connection() as conn:
        assert conn.execute("select count(*) n from appeals where btrim(description) = any(%s)", [texts]).fetchone()["n"] == 0
    same = next(r for r in rows if r["address"] == "ул. Киевская, д. 103")
    house = client.get("/api/houses", params={"search": "Киевская 103", "limit": 1}).json()[0]
    before = client.get(f"/api/houses/{house['id']}").json()["open_appeals"]
    assert before and before[0]["problem"]["code"] == "no_heating"                      # по дому уже есть открытое обращение о том же

    res = temp.upload("new_appeals_demo.csv", data, texts).json()
    assert {k: v for k, v in res.items() if k != "top"} == {"rows": len(rows), "added": len(rows), "opened": len(rows), "history": 0,
                                                              "duplicates": 0, "no_text": 0, "no_house": 1}
    assert len(res["top"]) == 5 and [i["score"] for i in res["top"]] == sorted((i["score"] for i in res["top"]), reverse=True)
    assert all(i["received"] in ("2026-11-16", "2026-11-17") and i["uk"] for i in res["top"])
    cards = {r["address"]: temp.card(temp.find(r["description"])[0]) for r in rows}
    assert {c["problem"]["code"] for c in cards.values()} >= {"no_heating", "roof_leak", "lift", "cleaning", "billing"}
    assert len({c["state"]["severity"] for c in cards.values()}) == 4                  # все четыре тяжести
    assert [a for a, c in cards.items() if c["house"] is None] == ["ул. Суздальская"]
    assert all(c["house"]["uk"] and c["house"]["address"] for a, c in cards.items() if a != "ул. Суздальская")
    heat = cards[same["address"]]
    assert heat["house"]["id"] == house["id"] and heat["assignee"] == before[0]["assignee"] and heat["apartment"] == "47"
    assert {o["id"]: o["same_problem"] for o in heat["related_open"]}[before[0]["id"]] is True
    letter = draft(client, heat["id"], kind="uk_request")                              # в письмо не попадают ни имя, ни телефон из текста
    assert letter["check"] == [] and "Соколова" not in letter["body"] and "555" not in letter["body"] and "кв. 47" in letter["body"]
    assert temp.row(cards["ул. Суздальская"]["id"])["brief"] == {"kind": "flag", "text": "Номер дома не указан"}

    again = temp.upload("new_appeals_demo.csv", data).json()
    assert (again["added"], again["duplicates"], again["top"]) == (0, len(rows), [])


def test_import_xlsx_parquet_and_known_appeals(client, temp):
    import pyarrow as pa
    import pyarrow.parquet as pq
    from openpyxl import Workbook

    mark = "Проверка загрузки таблицей: "
    wb = Workbook()
    wb.active.append(["Appeal_Date", "DESCRIPTION", "address", "municipality", "subject", "номер строки"])
    wb.active.append([datetime(2026, 11, 14, 10, 30), mark + "течёт крыша над подъездом.", HOME, 27701000, "Многоквартирные дома", 1])
    wb.active.append([None, None, None, None, None, None])
    wb.active.append([date(2026, 11, 14), mark + "не вывозят мусор с площадки.", None, None, "Мусор", 2])
    buf = io.BytesIO()
    wb.save(buf)
    res = temp.upload("таблица.xlsx", buf.getvalue(), [mark + "течёт крыша над подъездом.", mark + "не вывозят мусор с площадки."]).json()
    assert {k: v for k, v in res.items() if k != "top"} == {"rows": 2, "added": 2, "opened": 1, "history": 1, "duplicates": 0, "no_text": 0, "no_house": 1}
    roof = temp.card(res["top"][0]["id"])
    assert roof["received"] == "2026-11-14" and roof["house"]["uk"] and roof["problem"]["code"] == "roof_leak" and roof["topic"] == "Протечка кровли"
    trash = temp.card(temp.find(mark + "не вывозят мусор с площадки.")[0])
    assert trash["is_open"] is False and trash["house"] is None and trash["subject"] == "Мусор" and trash["received"] == "2026-11-14"

    # столбца subject нет — обращение открывается; строки без текста пропускаются
    text = mark + "в подъезде не горит свет."
    buf = io.BytesIO()
    pq.write_table(pa.table({"description": [text, None, "   "], "appeal_date": ["2026-11-13"] * 3, "address": [HOME, HOME, None],
                             "answer": [None, None, None], "agency": ["x", "y", "z"]}), buf)
    res = temp.upload("new.parquet", buf.getvalue(), [text]).json()
    assert {k: v for k, v in res.items() if k != "top"} == {"rows": 3, "added": 1, "opened": 1, "history": 0, "duplicates": 0, "no_text": 2, "no_house": 0}
    light = temp.card(res["top"][0]["id"])
    assert light["subject"] == "Многоквартирные дома" and light["is_open"] and light["received"] == "2026-11-13" and light["problem"]["code"] == "lighting"

    # строки из первой загрузки базы узнаются как уже известные: и в parquet, и в CSV
    with pool.connection() as conn:
        known = conn.execute("""select received, applicant, address, description, subject, subsubject, municipality, answer from appeals
                                where id <= 46802 and address is not null and applicant is not null order by id desc limit 3""").fetchall()
        total = conn.execute("select count(*) n from appeals").fetchone()["n"]
    cols = {"appeal_date": [k["received"].isoformat() for k in known], "applicant_name": [k["applicant"] for k in known]} | \
           {c: [k[c] for k in known] for c in ("address", "description", "subject", "subsubject", "municipality", "answer")}
    buf = io.BytesIO()
    pq.write_table(pa.table(cols), buf)
    res = temp.upload("old.parquet", buf.getvalue()).json()
    assert (res["rows"], res["added"], res["duplicates"]) == (3, 0, 3)
    as_csv = table(list(cols), list(zip(*cols.values())))
    res = temp.upload("old.csv", as_csv).json()
    assert (res["rows"], res["added"], res["duplicates"]) == (3, 0, 3)
    with pool.connection() as conn:
        assert conn.execute("select count(*) n from appeals").fetchone()["n"] == total


def test_file_house_lookup_is_the_manual_one(client):
    """При загрузке файла дом ищется по домам из памяти, при ручном вводе — запросами к базе: ответ обязан совпадать."""
    from api.main import find_house, new_batch
    typed = ["Гайдара 90", "УЛ. ГАЙДАРА, Д. 90", "ул. Киевская, д. 105", "ул. Киевская, д. 104", "Гагарина 22", "пр-кт Мира, д. 5", "ул. Мира, д. 5",
             "ул. Суздальская", NEW_STREET, "Невского 143", "ул. Кирова, д. 59А", "ул. Кирова 61 к1", "Московский пр-кт 35", "д. 5", "", None]
    with pool.connection() as conn:
        houses = new_batch(conn)["houses"]
        known = conn.execute("""select municipality, address from (select distinct municipality, address from appeals where address is not null) x
                                order by md5(municipality || address) limit 250""").fetchall()
        asked = [(r["municipality"], r["address"]) for r in known] + [("27701000", a) for a in typed] + [("27510000", a) for a in typed[:4]] + [("нет такого", HOME)]
        found = [find_house(conn, m, a) for m, a in asked]
        assert [find_house(conn, m, a, houses.get(m, [])) for m, a in asked] == found
        assert sum(h is not None for h in found) > 150 and found[250] == found[251] is not None and found[258] is None


def test_import_refuses_bad_files(client, temp, monkeypatch):
    with pool.connection() as conn:
        total = conn.execute("select count(*) n from appeals").fetchone()["n"]
    ok = table(["description"], [["Проверка отказа: строка не должна попасть в базу."]])
    texts = ["Проверка отказа: строка не должна попасть в базу."] + [f"Проверка отказа: строка {k}." for k in range(4)]
    assert client.post("/api/import", content=ok).status_code == 422                                   # без имени файла
    assert temp.upload("new.txt", ok, texts).status_code == 400                                         # формат не тот
    assert temp.upload("new.csv", b"").status_code == 400
    assert temp.upload("new.csv", table(["text", "address"], [["что-то", HOME]])).status_code == 400    # нет столбца description
    assert temp.upload("new.xlsx", b"this is not a spreadsheet").status_code == 400
    assert temp.upload("new.parquet", ok).status_code == 400
    assert intake.MAX_ROWS == 20_000 and intake.MAX_BYTES == 50 * 1024 * 1024
    monkeypatch.setattr(intake, "MAX_ROWS", 3)
    r = temp.upload("new.csv", table(["description"], [[f"Проверка отказа: строка {k}."] for k in range(4)]))
    assert r.status_code == 413 and "строк" in r.json()["detail"]
    monkeypatch.setattr("api.main.MAX_BYTES", 100)
    r = temp.upload("new.csv", ok + b"\n" * 200)
    assert r.status_code == 413 and "50 МБ" in r.json()["detail"]
    with pool.connection() as conn:
        assert conn.execute("select count(*) n from appeals").fetchone()["n"] == total
