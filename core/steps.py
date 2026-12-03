"""Одна строка «почему» в очереди и один следующий шаг в карточке обращения.

Чистые функции: на вход уже посчитанное состояние обращения, на выход текст для инспектора.
Правила, их порядок и тексты — docs/api.md, раздел «Вторая версия».
"""
import re
from datetime import date

# запрос в УК отправлен, ответа ещё нет: второй запрос по той же проблеме в этом доме не нужен
UK_PENDING = ("ждём ответ", "ответа нет, срок вышел")

_QUOTES = re.compile(r"[«»\"'“”„]")
_ORG_FORM = re.compile(r"^(?:ООО|АО|ОАО|ЗАО|МУП|МП)\b\s*")


def ddmm(d: date) -> str:
    return d.strftime("%d.%m") if d else "—"


def uk_short_name(name: str) -> str:
    """«ООО "УК "БалтДом"» -> «УК БалтДом»: без организационной формы и кавычек внутри."""
    s = " ".join(_QUOTES.sub(" ", name or "").split())
    return _ORG_FORM.sub("", s)


def pending_same(related: list):
    """Первое из открытых обращений дома, по которому уже ждут ответ УК по такой же проблеме."""
    return next((o for o in related if o["same_problem"] and o["uk_status"] in UK_PENDING), None)


def brief(row: dict, sent: date = None, house_pending: bool = False) -> dict:
    """row — строка очереди; sent — день последнего запроса в УК; house_pending — по дому уже ждут ответ УК
    по другому открытому обращению с тем же типом проблемы. Берётся первое подходящее правило."""
    def state(text):
        return {"kind": "state", "text": text}

    def flag(text):
        return {"kind": "flag", "text": text}

    uk = row["uk_status"]
    if row["knm_date"]:
        return state(f"Проверка назначена на {ddmm(row['knm_date'])}")
    if uk == "ответа нет, срок вышел":
        return state(f"УК не ответила в срок (до {ddmm(row['uk_due'])})")
    if uk == "ждём ответ":
        return state(f"Запрос в УК отправлен {ddmm(sent)} · ждём до {ddmm(row['uk_due'])}")
    if uk in ("устранено", "не устранено"):
        return state(f"УК ответила: {uk}")
    if uk == "письмо направлено":
        return state("В УК направлено информационное письмо")
    if not row["house_id"]:
        return flag("Номер дома не указан")
    if not row["uk_inn"]:
        return flag("Управляющая компания не найдена")
    if house_pending:
        return flag("По дому уже отправлен запрос в УК")
    reasons = row["reasons"] or []
    return {"kind": "reason", "text": reasons[min(1, len(reasons) - 1)]["text"] if reasons else ""}


def next_step(state: dict, uk, related: list, reply_due: date) -> dict:
    """Главная кнопка карточки открытого обращения. uk — управляющая компания дома или None; related — related_open."""
    def step(code, title, why):
        return {"code": code, "title": title, "why": why}

    st, knm = state["uk_status"], state["knm_date"]
    if state["citizen_status"] == "итоговый ответ":
        return step("closed", "Закрыть обращение", "Итоговый ответ заявителю отправлен.")
    if st == "ждём ответ":
        return step("uk_answered", "Отметить ответ управляющей компании", f"Запрос отправлен, срок ответа — до {ddmm(state['uk_due'])}.")
    if st == "ответа нет, срок вышел" and not knm:
        return step("knm_planned", "Назначить проверку", f"УК не ответила на запрос в срок (до {ddmm(state['uk_due'])}).")
    if st == "не устранено" and not knm:
        return step("knm_planned", "Назначить проверку", "УК сообщила, что нарушение не устранено.")
    if st == "нет запроса":
        if not uk:
            return step("choose_uk", "Выбрать управляющую компанию", "В реестре лицензий управляющая компания дома не найдена.")
        other = pending_same(related)
        if other:
            return step("citizen_answer", "Ответить заявителю",
                        f"По дому уже отправлен запрос в УК по такой же проблеме (обращение № {other['id']}): второй запрос не нужен.")
        return step("uk_request", f"Запросить управляющую компанию «{uk_short_name(uk['name'])}»",
                    "Письмо готово: без имени и телефона заявителя. Ответ — три рабочих дня.")
    return step("citizen_answer", "Ответить заявителю", f"Срок ответа — до {ddmm(reply_due)}.")
