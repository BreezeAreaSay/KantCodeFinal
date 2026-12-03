"""Обезличивание текста перед письмом в управляющую компанию.

Три шага: правила до модели, модель (если есть), правила после. Этот модуль — правила.
Номер квартиры не выбрасывается, а вынимается отдельно: он нужен, если проблема в конкретной квартире.
"""
import re

PHONE = re.compile(r"(?:\+7|\b8)[\s\-(]*\d{3}[\s\-)]*\d{3}[\s\-]*\d{2}[\s\-]*\d{2}\b|\b\d{2,3}[-\s]\d{2}[-\s]\d{2}\b")
EMAIL = re.compile(r"[\w.+-]+@[\w-]+\.[\w.-]+")
# Фамилия Имя Отчество: третье слово с окончанием отчества — так меньше ложных срабатываний на названия улиц
FIO_FULL = re.compile(r"\b[А-ЯЁ][а-яё]+(?:-[А-ЯЁ][а-яё]+)?\s+[А-ЯЁ][а-яё]+\s+[А-ЯЁ][а-яё]+(?:вич|вна|ична|ьич|оглы|кызы)\b")
FIO_INITIALS = re.compile(r"\b[А-ЯЁ][а-яё]+\s+[А-ЯЁ]\.\s?[А-ЯЁ]\.|\b[А-ЯЁ]\.\s?[А-ЯЁ]\.\s?[А-ЯЁ][а-яё]+")
DOCS = re.compile(r"\b\d{4}\s?\d{6}\b|\b\d{3}-\d{3}-\d{3}\s?\d{2}\b|(?:лицев\w+ сч[её]т\w*|л/с)\s*№?\s*\d+", re.I)
MASK = re.compile(r"\[скрыто\]")
APARTMENT = re.compile(r"\b(?:кв\.?|квартир[аеуы]?)\s*№?\s*(\d+[а-я]?)\b", re.I)


def extract_apartment(text: str):
    m = APARTMENT.search(text or "")
    return m.group(1) if m else None


def scrub(text: str) -> dict:
    """Убирает персональные данные. Возвращает очищенный текст и что было найдено."""
    found = {}
    out = text or ""
    for name, rx in (("телефон", PHONE), ("почта", EMAIL), ("документ", DOCS), ("фио", FIO_FULL), ("фио", FIO_INITIALS), ("маркер", MASK)):
        hits = rx.findall(out)
        if hits:
            found[name] = found.get(name, 0) + len(hits)
            out = rx.sub(" ", out)
    apartment = extract_apartment(out)
    out = APARTMENT.sub(" ", out)
    out = re.sub(r"\s+([,.;:!?])", r"\1", re.sub(r"[ \t]{2,}", " ", out))
    out = re.sub(r",\s*(?=[,.])", "", out).strip()
    return {"text": out, "found": found, "apartment": apartment}


def leaks(text: str, allow_apartment: bool) -> list:
    """Проверка готового письма: список того, что в нём осталось лишнего. Пустой список — чисто."""
    problems = []
    for name, rx in (("телефон", PHONE), ("почта", EMAIL), ("документ", DOCS), ("ФИО", FIO_FULL), ("ФИО с инициалами", FIO_INITIALS), ("маркер [скрыто]", MASK)):
        if rx.search(text or ""):
            problems.append(name)
    if not allow_apartment and APARTMENT.search(text or ""):
        problems.append("номер квартиры")
    return problems
