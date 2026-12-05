"""Собирает docs/Помощник-инспектора.pdf из описания продукта в README.md (всё до пометки «выше — описание продукта»).

    pip install markdown
    python3 docs/make_pdf.py [путь к Chrome или Chromium]

Нужен Chrome или Chromium: PDF печатает он. Картинки берутся из docs/img.
"""

import pathlib
import shutil
import subprocess
import sys
import tempfile

import markdown

ROOT = pathlib.Path(__file__).resolve().parent.parent
MARK = "<!-- выше — описание продукта"

CSS = """
@font-face { font-family: Inter; src: url(FONTS/inter-cyrillic.woff2) format("woff2"); unicode-range: U+0400-04FF; }
@font-face { font-family: Inter; src: url(FONTS/inter-latin.woff2) format("woff2"); }
@page { size: A4; margin: 16mm 15mm 18mm; }
@page wide { size: A4 landscape; margin: 12mm 12mm; }
.wide { page: wide; }
.wide img { border: none; margin: 0; }
h2.wide { border-top: none; margin-top: 0; padding-top: 0; }
body { font-family: Inter, "Segoe UI", Arial, sans-serif; font-size: 10.5pt; line-height: 1.5; color: #1b1d21; }
h1 { font-size: 24pt; margin: 0 0 6pt; letter-spacing: -0.01em; }
h2 { font-size: 15pt; margin: 20pt 0 6pt; padding-top: 6pt; border-top: 1px solid #e2e4e8; break-after: avoid; }
h3 { font-size: 12pt; margin: 14pt 0 4pt; break-after: avoid; }
p, li { margin: 3pt 0; }
ul, ol { padding-left: 16pt; }
img { width: 100%; border: 1px solid #d5d8de; border-radius: 6px; margin: 6pt 0 4pt; break-inside: avoid; }
table { border-collapse: collapse; width: 100%; margin: 6pt 0; font-size: 9.5pt; break-inside: avoid; }
th, td { border: 1px solid #d5d8de; padding: 4pt 6pt; text-align: left; vertical-align: top; }
th { background: #f1f3f6; }
code { font-family: Consolas, monospace; font-size: 9pt; background: #f1f3f6; padding: 0 3px; border-radius: 3px; }
a { color: #2563eb; text-decoration: none; }
.cover-note { color: #5b6170; }
"""


def main() -> None:
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    text = text.split(MARK)[0]
    # ссылка на сам PDF внутри PDF не нужна
    # ссылки на файлы репозитория и содержание с якорями в PDF не нужны
    skip = ("docs/Помощник-инспектора.pdf", "docs/diagram/", "**Содержание:**")
    text = "\n".join(line for line in text.splitlines() if not any(s in line for s in skip))
    body = markdown.markdown(text, extensions=["tables"])
    # схема широкая: печатаем её на отдельной альбомной странице
    body = body.replace('<h2>Как это работает</h2>\n<p><img alt="Схема работы сервиса"',
                        '<h2 class="wide">Как это работает</h2>\n<p class="wide"><img alt="Схема работы сервиса"')
    css = CSS.replace("FONTS", (ROOT / "design" / "fonts").as_uri())
    html = f'<!doctype html><html lang="ru"><head><meta charset="utf-8"><style>{css}</style></head><body>{body}</body></html>'
    chrome = sys.argv[1] if len(sys.argv) > 1 else next(
        (c for c in ("google-chrome", "chromium", "chromium-browser", "chrome") if shutil.which(c)), None
    )
    if not chrome:
        sys.exit("Нужен Chrome или Chromium: укажите путь к нему первым параметром.")
    out = ROOT / "docs" / "Помощник-инспектора.pdf"
    with tempfile.TemporaryDirectory() as tmp:
        # страница лежит в корне проекта, чтобы пути docs/img/... из README работали как есть
        page = pathlib.Path(tmp) / "page.html"
        page.write_text(html.replace('src="docs/', f'src="file://{ROOT}/docs/'), encoding="utf-8")
        subprocess.run(
            [chrome, "--headless", "--no-sandbox", "--disable-gpu", "--no-pdf-header-footer",
             f"--print-to-pdf={out}", page.as_uri()],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    print(out)


if __name__ == "__main__":
    main()
