"""Письма: собираются из шаблона, а не пишутся моделью. Образцы и источники — docs/zapros-v-uk.md."""
from datetime import date, timedelta

from .anonymize import leaks

MINISTRY = "Министерство регионального контроля (надзора) Калининградской области"


def _fmt(d: date) -> str:
    return d.strftime("%d.%m.%Y")


def add_workdays(d: date, n: int) -> date:
    while n > 0:
        d += timedelta(days=1)
        if d.weekday() < 5:
            n -= 1
    return d


def _place(address: str, apartment, need_apartment: bool) -> str:
    return f"{address}, кв. {apartment}" if need_apartment and apartment else address


def uk_request(problem: dict, address: str, apartment, uk: dict, today: date, answer_days: int = 3, about: str = "") -> dict:
    """Уточняющий запрос. about — формулировка сути от модели; если её нет, берётся из типа проблемы."""
    req = problem["request"]
    deadline = add_workdays(today, answer_days)
    place = _place(address, apartment, problem.get("apartment"))
    lines = [
        "О предоставлении информации", "",
        f"В {MINISTRY} (далее — Министерство) поступило обращение по вопросу {about or req['about']} "
        f"в многоквартирном доме по адресу: {place}.", "",
        f"В целях рассмотрения обращения прошу в срок до {_fmt(deadline)} сообщить:",
    ] + [f"{i}. {q}" for i, q in enumerate(req["questions"], 1)] + [
        "", f"К ответу прошу приложить подтверждающие материалы: {req['attachments']}.",
    ]
    body = "\n".join(lines)
    return {
        "kind": "uk_request", "to_name": (uk or {}).get("name") or "", "to_email": (uk or {}).get("email") or "",
        "subject": "О предоставлении информации", "body": body, "due_date": deadline.isoformat(),
        "apartment_included": bool(problem.get("apartment") and apartment),
        "check": leaks(body, allow_apartment=bool(problem.get("apartment"))),
    }


def info_letter(problem: dict, address: str, uk: dict, about: str = "") -> dict:
    """Информационное письмо по статье 46 закона № 248-ФЗ: когда нарушение уже не зафиксировать."""
    body = "\n".join([
        "О соблюдении обязательных требований", "",
        f"В {MINISTRY} поступило обращение по вопросу {about or problem['request']['about']} "
        f"в многоквартирном доме по адресу: {address}.", "",
        "В соответствии со статьёй 46 Федерального закона от 31.07.2020 № 248-ФЗ «О государственном контроле (надзоре) "
        "и муниципальном контроле в Российской Федерации» информирую о необходимости соблюдения обязательных требований "
        "при оказании услуг по содержанию общего имущества и придомовой территории многоквартирного дома "
        "и о недопущении подобных нарушений в дальнейшем.",
    ])
    return {"kind": "info_letter", "to_name": (uk or {}).get("name") or "", "to_email": (uk or {}).get("email") or "",
            "subject": "О соблюдении обязательных требований", "body": body, "due_date": None,
            "apartment_included": False, "check": leaks(body, allow_apartment=False)}


CITIZEN_KINDS = {
    "uk_letter_sent": "В управляющую компанию направлено письмо",
    "knm_planned": "Назначено контрольное мероприятие",
    "prescription_active": "По дому действует предписание",
}


def citizen_answer(kind: str, address: str, uk_name: str = "", knm_date: date = None, prescription_deadline: date = None) -> dict:
    """Ответ заявителю для трёх случаев, которые назвали эксперты. Это подстановка дат в текст, а не сочинение ответа."""
    head = f"{MINISTRY} (далее — Министерство), рассмотрев Ваше обращение, сообщает следующее."
    who = f" {uk_name}" if uk_name else ""
    if kind == "uk_letter_sent":
        text = (f"В адрес управляющей организации{who}, в управлении которой находится многоквартирный дом по адресу: {address}, "
                "Министерством направлено письмо о необходимости соблюдения обязательных требований и недопущении подобных нарушений.")
    elif kind == "knm_planned":
        when = f" на {_fmt(knm_date)}" if knm_date else ""
        text = (f"По изложенным в обращении фактам в отношении управляющей организации{who} назначено контрольное (надзорное) "
                f"мероприятие{when}. О его результатах Вам будет сообщено дополнительно.")
    elif kind == "prescription_active":
        until = f" со сроком исполнения до {_fmt(prescription_deadline)}" if prescription_deadline else ""
        text = (f"По указанному в обращении нарушению в многоквартирном доме по адресу: {address} управляющей организации{who} "
                f"ранее выдано предписание{until}. После истечения срока Министерством будет проведена проверка его исполнения.")
    else:
        raise ValueError(kind)
    return {"kind": kind, "title": CITIZEN_KINDS[kind], "body": head + "\n\n" + text}
