"""Обработчик заданий для локальной модели. Отдельный процесс: сервер от него не зависит.

    python -m worker.llm_worker                 # работает с моделью через Ollama
    python -m worker.llm_worker --dry-run       # без модели: проверка самой очереди заданий

Берёт из таблицы jobs задания «analyze», спрашивает модель о типе проблемы и сути для письма,
записывает результат в обращение и пересчитывает его приоритет. Если модель недоступна или ответила
не по схеме, обращение остаётся с типом, который определили правила: задание помечается ошибкой.

Настройки (переменные окружения): OLLAMA_URL (по умолчанию http://127.0.0.1:11434), LLM_MODEL.
"""
import argparse, json, os, time, urllib.request

from core import db
from core.anonymize import leaks, scrub
from core.problems import ProblemTypes
from core.state import recompute

OLLAMA_URL = os.environ.get("OLLAMA_URL", "http://127.0.0.1:11434")
MODEL = os.environ.get("LLM_MODEL", "gemma3:4b")

SYSTEM = """Ты помогаешь инспектору жилищного надзора. По тексту обращения жителя верни JSON:
{"code": "<один из кодов>", "about": "<суть проблемы одной фразой в родительном падеже, без оценок и эмоций>", "apartment_needed": true|false}
Коды: %s. Если ни один не подходит, верни "topic".
Не включай в ответ имена, телефоны, почту и номера документов.
apartment_needed: true, только если проблема находится в конкретной квартире или над ней.
Отвечай только JSON."""


def ask_model(text: str, types: ProblemTypes) -> dict:
    codes = ", ".join(f"{t['code']} — {t['label'].lower()}" for t in types.types)
    body = {"model": MODEL, "stream": False, "format": "json", "options": {"temperature": 0},
            "messages": [{"role": "system", "content": SYSTEM % codes}, {"role": "user", "content": text[:4000]}]}
    req = urllib.request.Request(OLLAMA_URL + "/api/chat", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.loads(json.loads(r.read().decode("utf-8"))["message"]["content"])


def handle(conn, job, types: ProblemTypes, dry_run: bool):
    a = conn.execute("select id, description, subsubject, problem_by from appeals where id = %s", [job["appeal_id"]]).fetchone()
    clean = scrub(a["description"])["text"]          # в модель уходит уже очищенный текст
    if dry_run:
        res = {"code": types.classify(clean, a["subsubject"] or "")["code"], "about": "", "apartment_needed": False}
    else:
        res = ask_model(clean, types)
    code = res.get("code")
    about = (res.get("about") or "").strip()
    if code != "topic" and code not in types.by_code:
        raise ValueError(f"модель вернула неизвестный код: {code!r}")
    if about and leaks(about, allow_apartment=False):
        about = ""                                  # в формулировку попали персональные данные — не используем её
    if a["problem_by"] != "инспектор":              # решение инспектора модель не перезаписывает
        conn.execute("update appeals set problem_code = %s, problem_by = %s, problem_about = %s where id = %s",
                     [code, "правила" if dry_run else "модель", about or None, a["id"]])
        recompute(conn, [a["id"]], types=types)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--once", action="store_true", help="обработать накопившиеся задания и выйти")
    a = ap.parse_args()
    types = ProblemTypes()
    conn = db.connect(autocommit=False)
    while True:
        job = conn.execute("""update jobs set status = 'в работе', started_at = now()
                              where id = (select id from jobs where status = 'новое' order by id for update skip locked limit 1)
                              returning id, kind, appeal_id""").fetchone()
        conn.commit()
        if not job:
            if a.once:
                break
            time.sleep(1)
            continue
        try:
            res = handle(conn, job, types, a.dry_run)
            conn.execute("update jobs set status = 'готово', finished_at = now(), result = %s::jsonb where id = %s", [json.dumps(res, ensure_ascii=False), job["id"]])
        except Exception as e:  # noqa: BLE001
            conn.rollback()
            conn.execute("update jobs set status = 'ошибка', finished_at = now(), error = %s where id = %s", [repr(e)[:500], job["id"]])
        conn.commit()
        print("задание", job["id"], "обращение", job["appeal_id"], flush=True)


if __name__ == "__main__":
    main()
