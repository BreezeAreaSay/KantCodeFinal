"""Общее для проверок сервера: один клиент на весь прогон и уборка за собой.

База общая с запущенным сервером, поэтому каждый тест убирает всё, что создал: обращения, их события,
задания и состояния, а также дома, которые появились вместе с этими обращениями.
"""
import pytest
from fastapi.testclient import TestClient

from api.main import app, pool, types
from core.state import recompute, today_of


@pytest.fixture(scope="session")
def client():
    # пул соединений нельзя открыть второй раз, поэтому клиент один на все файлы с тестами
    with TestClient(app) as c:
        yield c


class Temp:
    """Временные обращения теста. Запоминает номера и тексты: по тексту находятся строки, добавленные файлом."""

    def __init__(self, client):
        self.client, self.ids, self.texts = client, [], []
        with pool.connection() as conn:
            row = conn.execute("select (select max(id) from appeals) as a, (select max(id) from houses) as h").fetchone()
        self.since_appeal, self.since_house = row["a"], row["h"]

    def new(self, text, address=None, **fields):
        self.texts.append(text.strip())
        r = self.client.post("/api/appeals", json={"text": text, "address": address, **fields})
        assert r.status_code == 200, r.text
        self.ids.append(r.json()["id"])
        return r.json()

    def event(self, appeal_id, action, **payload):
        r = self.client.post(f"/api/appeals/{appeal_id}/events", json={"type": action, "payload": payload, "author": 1})
        assert r.status_code == 200, r.text
        return r.json()

    def card(self, appeal_id):
        return self.client.get(f"/api/appeals/{appeal_id}").json()

    def row(self, appeal_id):
        """Строка очереди этого обращения."""
        assignee = self.card(appeal_id)["assignee"]
        items = self.client.get("/api/queue", params={"assignee": assignee, "limit": 200}).json()["items"]
        return next(i for i in items if i["id"] == appeal_id)

    def upload(self, filename, data, texts=()):
        """Загрузка файла; texts — тексты его строк, чтобы потом найти и убрать добавленное."""
        self.texts += [t.strip() for t in texts]
        return self.client.post("/api/import", params={"filename": filename}, content=data, headers={"Content-Type": "application/octet-stream"})

    def find(self, text):
        """Номера добавленных в этом тесте обращений с таким текстом."""
        with pool.connection() as conn:
            return [r["id"] for r in conn.execute("select id from appeals where id > %s and description = %s order by id", [self.since_appeal, text.strip()])]

    def overdue(self, appeal_id, sent_days_ago=10, due_days_ago=5):
        """Запрос в УК ушёл раньше, и срок ответа уже вышел: действием через сервер этого не сделать, не трогая «сегодня» всей базы."""
        with pool.connection() as conn:
            today = today_of(conn)
            conn.execute("update events set event_date = %s::date - %s::int, due_date = %s::date - %s::int where appeal_id = %s and type = 'uk_request_sent'",
                         [today, sent_days_ago, today, due_days_ago, appeal_id])
            recompute(conn, [appeal_id], today=today, types=types)

    def cleanup(self):
        with pool.connection() as conn:
            ids = [r["id"] for r in conn.execute("select id from appeals where id > %s and (id = any(%s) or description = any(%s))",
                                                 [self.since_appeal, self.ids, self.texts])]
            for table, col in (("jobs", "appeal_id"), ("events", "appeal_id"), ("appeal_state", "appeal_id"), ("appeals", "id")):
                conn.execute(f"delete from {table} where {col} = any(%s)", [ids])
            conn.execute("""delete from houses h where h.id > %s and h.houseguid is null
                            and not exists (select 1 from appeals a where a.house_id = h.id)""", [self.since_house])


@pytest.fixture
def temp(client):
    t = Temp(client)
    try:
        yield t
    finally:
        t.cleanup()
