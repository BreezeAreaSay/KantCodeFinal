"""Приоритет обращения: сумма причин, каждая видна инспектору.

Чистая функция: на вход обращение, сведения о доме и «сегодня», на выход балл и список причин.
Веса лежат в config/problem_types.json, раздел weights.
"""
from datetime import date

from .problems import ProblemTypes, in_season


def _days(n: int) -> str:
    a, b = abs(n) % 100, abs(n) % 10
    word = "дней" if 10 < a < 20 else "день" if b == 1 else "дня" if 1 < b < 5 else "дней"
    return f"{n} {word}"


def _residents(n: int) -> str:
    a, b = n % 100, n % 10
    return "жилец" if b == 1 and a != 11 else "жильца" if 1 < b < 5 and not 10 < a < 20 else "жильцов"


def score(problem: dict, appeal_date: date, today: date, ctx: dict, types: ProblemTypes) -> dict:
    """ctx: other_applicants (int), repeat_applicant (bool), prescription (dict|None: same, deadline),
    uk_rating (int|None), manual (int)."""
    w = types.weights
    reasons = []

    def add(code, text, points):
        if points:
            reasons.append({"code": code, "text": text, "points": points})

    # 1. тяжесть
    severity = problem["severity"]
    season_now = in_season(problem.get("season"), today.month)
    if season_now and problem.get("severity_in_season") is not None:
        severity = max(severity, problem["severity_in_season"])
    add("severity", f"{problem['label']}: {types.severity_labels[severity]}", w["severity"][str(severity)])
    if season_now:
        add("season", "Сейчас сезон, когда эта проблема опаснее всего", w["in_season"])
    if problem.get("perishable"):
        add("perishable", "Позже нарушение будет не зафиксировать", w["perishable"])

    # 2. нормативный срок устранения
    age = (today - appeal_date).days
    norm_overdue = None
    if problem.get("norm_days") is not None:
        norm_overdue = age - problem["norm_days"]
        if norm_overdue > 0:
            norm = "немедленно" if problem["norm_days"] == 0 else _days(problem["norm_days"]).replace("день", "сутки").replace("дня", "суток").replace("дней", "суток")
            note = "" if problem.get("norm_verified") else " (срок рабочий, в документе прямо не назван)"
            add("norm", f"Норматив устранения — {norm}, с обращения прошло {_days(age)}{note}",
                min(w["norm_overdue_max"], w["norm_overdue_base"] + w["norm_overdue_per_day"] * norm_overdue))

    # 3. срок ответа заявителю
    days_left = types.cfg["reply_days"] - age
    if days_left < 0:
        add("reply", f"Срок ответа заявителю вышел {_days(-days_left)} назад", w["reply_overdue"])
    elif days_left <= 3:
        add("reply", "Срок ответа заявителю истекает сегодня" if days_left == 0 else f"До срока ответа заявителю {_days(days_left)}", w["reply_3_days"])
    elif days_left <= 7:
        add("reply", f"До срока ответа заявителю {_days(days_left)}", w["reply_7_days"])
    elif days_left <= 14:
        add("reply", f"До срока ответа заявителю {_days(days_left)}", w["reply_14_days"])

    # 4. история дома
    others = ctx.get("other_applicants") or 0
    if others:
        add("others", f"На дом за 90 дней жалуются ещё {others} {_residents(others)}",
            min(w["other_applicants_max"], w["other_applicant"] * others))
    pr = ctx.get("prescription")
    if pr:
        dl = date.fromisoformat(pr["deadline"]).strftime("%d.%m.%Y")
        if pr.get("same"):
            add("prescription", f"По дому действует предписание по такому же нарушению, срок до {dl}", w["prescription_same"])
        else:
            add("prescription", f"По дому действует предписание, срок до {dl}", w["prescription_other"])
    if ctx.get("repeat_applicant"):
        add("repeat", "Заявитель обращается по этому дому повторно", w["repeat_applicant"])
    rating = ctx.get("uk_rating")
    if rating is not None and rating < w["low_rating_threshold"]:
        add("rating", f"У управляющей компании низкий рейтинг: {rating} из 100", w["low_rating"])
    if ctx.get("manual"):
        add("manual", "Приоритет изменён инспектором", ctx["manual"])

    return {
        "score": sum(r["points"] for r in reasons),
        "severity": severity,
        "severity_label": types.severity_labels[severity],
        "days_left": days_left,
        "age_days": age,
        "norm_overdue_days": norm_overdue if norm_overdue and norm_overdue > 0 else None,
        "reasons": sorted(reasons, key=lambda r: -r["points"]),
    }
