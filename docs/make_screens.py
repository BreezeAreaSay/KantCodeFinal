"""Снимает скриншоты экранов для README и PDF в docs/img с работающего сервера.

    pip install playwright && python3 -m playwright install chromium
    python3 docs/make_screens.py [адрес сервера]      # по умолчанию http://127.0.0.1:8000

Нужен сервер с демо-данными (`inspector demo`) и тестовыми аккаунтами (AUTH_DEMO=1, AUTH_LOCAL_HTTP=1).
Номера обращений, домов и УК ниже подобраны под демо-данные выгрузки организаторов.
"""

import os
import pathlib
import sys
import time

from playwright.sync_api import sync_playwright

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8000"
OUT = pathlib.Path(__file__).resolve().parent / "img"
PASSWORD = "inspector-demo"

# (файл, логин, путь, сколько ждать после загрузки, действие перед снимком)
SHOTS = [
    ("home", "demo.inspector1", "/", 6, None),
    ("appeal", "demo.inspector1", "/appeals/45046", 4, None),
    ("chain", "demo.inspector1", "/appeals/44862", 4, "chain"),
    # docs/img/deadlines.jpg — календарь администратора, снят вручную; скрипт его не трогает
    ("visits", "demo.inspector1", "/visits?day=2026-11-18", 6, None),
    ("house", "demo.inspector1", "/houses/3537", 4, None),
    ("company", "demo.inspector1", "/companies/3906204305", 4, None),
    ("manager", "demo.manager", "/", 6, None),
    ("inbox", "demo.manager", "/inbox", 4, None),
    ("inbox-letter", "demo.manager", "/inbox", 4, "open:№ 44812"),
    ("load", "demo.manager", "/load", 4, None),
]


def login(page, user):
    page.goto(BASE + "/")
    page.wait_for_load_state("networkidle")
    page.evaluate(
        """async ([login, password]) => {
            await fetch('/api/auth/logout', {method: 'POST'}).catch(() => {});
            const r = await fetch('/api/auth/login', {method: 'POST',
                headers: {'content-type': 'application/json'}, body: JSON.stringify({login, password})});
            if (!r.ok) throw new Error('вход не удался: ' + r.status);
        }""",
        [user, PASSWORD],
    )


def main():
    proxy = os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
    with sync_playwright() as p:
        browser = p.chromium.launch(proxy={"server": proxy, "bypass": "localhost,127.0.0.1"} if proxy else None)
        page = browser.new_page(viewport={"width": 1440, "height": 900}, device_scale_factor=1)
        current = None
        for name, user, path, wait, action in SHOTS:
            if user != current:
                login(page, user)
                current = user
            page.goto(BASE + path)
            page.wait_for_load_state("networkidle")
            time.sleep(wait)
            if action and action.startswith("open:"):
                page.get_by_text(action[5:], exact=True).first.click()
                time.sleep(3)
            if action == "chain":
                block = page.get_by_text("Цепочка проверок").first
                if block.count():
                    block.scroll_into_view_if_needed()
                    time.sleep(1)
            # имя заявителя на скриншотах для репозитория размываем
            page.evaluate("""() => document.querySelectorAll('.block__title').forEach(t => {
                if (t.textContent.startsWith('Что пишет заявитель'))
                    t.querySelectorAll('.block__aside').forEach(x => x.style.filter = 'blur(6px)');
            })""")
            page.screenshot(path=str(OUT / f"{name}.jpg"), type="jpeg", quality=88)
            print("снят", name)
        browser.close()


if __name__ == "__main__":
    main()
