"""Загрузка обращений файлом: чтение таблицы из .csv, .xlsx или .parquet.

Без базы: модуль превращает файл в строки с известными столбцами, а сервер добавляет их той же дорогой,
что и обращение, введённое вручную. Формат — как в выгрузке организаторов; docs/api.md, «Загрузка обращений файлом».
"""
import csv
import hashlib
import io
import os
import re
from datetime import date, datetime

# темы, которые ведёт жилищный надзор; остальные обращения нужны только для истории дома.
# Тот же список, что в scripts/load_db.py: по нему обращения открываются при первой загрузке базы
MINISTRY_TOPICS = ("Многоквартирные дома", "Содержание многоквартирного дома", "Управляющая компания",
                   "Теплоснабжение", "Горячее водоснабжение", "Плата за ЖКУ")
COLUMNS = ("description", "address", "appeal_date", "subject", "subsubject", "municipality", "applicant_name", "answer")
MAX_BYTES = 50 * 1024 * 1024
MAX_ROWS = 20_000


class BadFile(ValueError):
    """Файл не читается или в нём нет столбца с текстом."""


class TooLarge(ValueError):
    """Файл больше, чем сервер принимает за один раз."""


def cell(v) -> str:
    """Значение ячейки строкой: пусто и NaN — «», число 27701000.0 из Excel — «27701000»."""
    if v is None or v != v:
        return ""
    if isinstance(v, float) and v.is_integer():
        v = int(v)
    return str(v).strip()


def parse_date(v):
    """Дата обращения: ГГГГ-ММ-ДД, ДД.ММ.ГГГГ или дата из Excel. Не разобрали — None."""
    if isinstance(v, datetime):
        return v.date()
    if isinstance(v, date):
        return v
    s = cell(v)
    try:
        m = re.match(r"(\d{4})-(\d{1,2})-(\d{1,2})", s)
        if m:
            return date(int(m[1]), int(m[2]), int(m[3]))
        m = re.match(r"(\d{1,2})\.(\d{1,2})\.(\d{4})", s)
        if m:
            return date(int(m[3]), int(m[2]), int(m[1]))
    except ValueError:
        pass
    return None


def dup_key(received: date, applicant, address, text) -> tuple:
    """По чему узнаём обращение, которое уже есть в базе: дата, заявитель, адрес и текст."""
    return received, cell(applicant), cell(address), hashlib.md5(cell(text).encode("utf-8")).hexdigest()


def _csv(data: bytes):
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("cp1251", errors="replace")
    head = re.search(r"\S[^\n]*", text)
    head = head.group(0) if head else ""
    csv.field_size_limit(MAX_BYTES)  # обращение бывает длиннее 131 тыс. знаков, которые модуль csv разрешает по умолчанию
    return csv.reader(io.StringIO(text, newline=""), delimiter=";" if head.count(";") > head.count(",") else ",")


def _xlsx(data: bytes):
    from openpyxl import load_workbook  # тяжёлые библиотеки нужны только при загрузке файла
    return load_workbook(io.BytesIO(data), read_only=True, data_only=True).worksheets[0].iter_rows(values_only=True)


def _parquet(data: bytes):
    import pyarrow.parquet as pq
    t = pq.read_table(io.BytesIO(data))
    if t.num_rows > MAX_ROWS:
        raise TooLarge(f"В файле больше {MAX_ROWS} строк")
    yield t.column_names
    yield from zip(*(c.to_pylist() for c in t.columns))


def read_table(filename: str, data: bytes):
    """Возвращает (известные столбцы, которые есть в файле; строки-словари по этим столбцам).

    Регистр и пробелы в названиях столбцов не важны, лишние столбцы пропускаются, полностью пустые строки не считаются.
    """
    reader = {".csv": _csv, ".xlsx": _xlsx, ".parquet": _parquet}.get(os.path.splitext(filename or "")[1].lower())
    if not reader:
        raise BadFile("Формат не поддерживается: нужен файл .csv, .xlsx или .parquet")
    if not data:
        raise BadFile("Файл пустой")
    index, rows = None, []
    try:
        for raw in reader(data):
            if all(cell(v) == "" for v in raw):
                continue
            if index is None:  # первая непустая строка — названия столбцов
                index = {}
                for i, name in enumerate(raw):
                    name = "_".join(cell(name).lower().split())
                    if name in COLUMNS:
                        index.setdefault(name, i)
                if "description" not in index:
                    raise BadFile("В файле нет столбца description с текстом обращения")
                continue
            if len(rows) == MAX_ROWS:
                raise TooLarge(f"В файле больше {MAX_ROWS} строк")
            rows.append({name: raw[i] if i < len(raw) else None for name, i in index.items()})
    except (BadFile, TooLarge):
        raise
    except Exception as e:  # noqa: BLE001 — любой сбой разбора для инспектора означает одно: файл не тот
        raise BadFile(f"Файл не читается: {e}") from e
    if index is None:
        raise BadFile("В файле нет столбца description с текстом обращения")
    return list(index), rows
