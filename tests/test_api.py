"""Проверка сервера на загруженной базе: python -m pytest -q tests"""
import pytest
from fastapi.testclient import TestClient

from api.main import app


@pytest.fixture(scope="module")
def client():
    with TestClient(app) as c:
        yield c


def test_queue_sorted_and_explained(client):
    r = client.get("/api/queue", params={"limit": 20}).json()
    assert r["total"] > 0 and len(r["items"]) == 20
    scores = [i["score"] for i in r["items"]]
    assert scores == sorted(scores, reverse=True)
    for i in r["items"]:
        assert i["reasons"] and i["score"] == sum(x["points"] for x in i["reasons"])


def test_appeal_card_and_drafts(client):
    top = client.get("/api/queue", params={"limit": 1}).json()["items"][0]
    d = client.get(f"/api/appeals/{top['id']}").json()
    assert d["state"]["score"] == top["score"] and d["house"] is not None
    letter = client.post(f"/api/appeals/{top['id']}/draft", json={"kind": "uk_request"}).json()
    assert "поступило обращение" in letter["body"] and letter["check"] == []
    assert client.post(f"/api/appeals/{top['id']}/draft", json={"kind": "citizen_answer", "citizen_kind": "uk_letter_sent"}).json()["body"]


def test_new_appeal_full_cycle(client):
    text = ("Я, Иванов Иван Иванович, проживаю по адресу ул. Гайдара, д. 90, кв. 32. Уже две недели протекает крыша, "
            "в комнате мокрый потолок. Мой телефон 8-900-123-45-67")
    d = client.post("/api/appeals", json={"text": text, "address": "ул. Гайдара, д. 90"}).json()
    aid = d["id"]
    try:
        assert d["problem"]["code"] == "roof_leak" and d["apartment"] == "32" and d["state"]["severity"] == 3
        assert d["personal_data_found"].get("телефон") == 1 and d["personal_data_found"].get("фио") == 1
        letter = client.post(f"/api/appeals/{aid}/draft", json={"kind": "uk_request"}).json()
        assert "кв. 32" in letter["body"] and "Иванов" not in letter["body"] and "900" not in letter["body"] and letter["check"] == []
        d = client.post(f"/api/appeals/{aid}/events", json={"type": "uk_request_sent", "payload": {"body": letter["body"]}, "author": 1}).json()
        assert d["state"]["uk_status"] == "ждём ответ" and d["state"]["uk_due"]
        d = client.post(f"/api/appeals/{aid}/events", json={"type": "uk_answered", "payload": {"fixed": True, "note": "кровля отремонтирована"}}).json()
        assert d["state"]["uk_status"] == "устранено"
        d = client.post(f"/api/appeals/{aid}/events", json={"type": "citizen_answered", "payload": {"final": True}}).json()
        assert d["state"]["citizen_status"] == "итоговый ответ"
        d = client.post(f"/api/appeals/{aid}/events", json={"type": "closed", "payload": {"result": "устранено без проверки"}}).json()
        assert d["is_open"] is False and len(d["events"]) == 4
    finally:
        from core import db
        with db.connect(autocommit=True) as conn:
            conn.execute("delete from appeals where id = %s", [aid])


def test_other_screens(client):
    q = client.get("/api/queue", params={"limit": 50}).json()["items"]
    hid = next(i["house_id"] for i in q if i["house_id"])
    h = client.get(f"/api/houses/{hid}").json()
    assert h["timeline"] and "stats" in h
    inn = next(i["uk"]["inn"] for i in q if i["uk"])
    c = client.get(f"/api/companies/{inn}").json()
    assert c["name"] and "stats" in c
    dl = client.get("/api/deadlines", params={"days": 7}).json()
    assert dl["total"] > 0 and all(dl["items"][k]["date"] <= dl["items"][k + 1]["date"] for k in range(len(dl["items"]) - 1))
    assert len(client.get("/api/load").json()["inspectors"]) == 20
    assert client.get("/api/meta").json()["counts"]["open"] > 0
    assert "points" in client.get("/api/visits").json()


def test_new_appeal_finds_house_however_address_is_typed(client):
    """Адрес набран от руки, с квартирой или так, как дом пишут жители: обращение всё равно попадает на дом из реестра."""
    from api.main import pool
    made = []
    try:
        ids = set()
        for address in ("ул. Гайдара, д. 90", "Гайдара 90", "ул. Гайдара, д. 90, кв. 32"):
            d = client.post("/api/appeals", json={"text": "В подъезде не убирают уже месяц", "address": address}).json()
            made.append(d["id"])
            assert d["house"] and d["house"]["uk"], address
            ids.add(d["house"]["id"])
        assert len(ids) == 1
        assert d["apartment"] == "32" and "кв" not in d["address"]
        letter = client.post(f"/api/appeals/{made[1]}/draft", json={"kind": "uk_request"}).json()
        assert "ул. Гайдара, д. 90" in letter["body"]          # в письме адрес из реестра, а не «Гайдара 90»
        events = client.post(f"/api/appeals/{made[0]}/events", json={"type": "closed", "payload": {"result": "проверка"}}).json()
        assert events["is_open"] is False
        assert client.post(f"/api/appeals/{made[0]}/events", json={"type": "reopened"}).json()["is_open"] is True
    finally:
        with pool.connection() as conn:
            for table, col in (("jobs", "appeal_id"), ("events", "appeal_id"), ("appeal_state", "appeal_id"), ("appeals", "id")):
                conn.execute(f"delete from {table} where {col} = any(%s)", [made])
