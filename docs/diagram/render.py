"""Снимает docs/img/logika.png со схемы docs/diagram/logika.html.

    pip install playwright && python3 -m playwright install chromium
    python3 docs/diagram/render.py
"""

import pathlib

from playwright.sync_api import sync_playwright

HERE = pathlib.Path(__file__).resolve().parent
OUT = HERE.parent / "img" / "logika.png"

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 1600, "height": 900}, device_scale_factor=1.5)
    page.goto((HERE / "logika.html").as_uri())
    page.wait_for_load_state("networkidle")
    page.locator(".page").screenshot(path=str(OUT))
    browser.close()
print("готово:", OUT)
