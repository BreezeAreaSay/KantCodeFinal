//! Приоритет обращения: сумма причин, каждая видна инспектору.
//!
//! Чистая функция: на вход обращение, сведения о доме и «сегодня», на выход балл и список причин.
//! Веса лежат в config/problem_types.json, раздел weights.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};

use crate::letters::fmt_date;
use crate::problems::{Problem, ProblemTypes, in_season};

/// `null` в JSON читается как отсутствие значения: в Python `ctx.get(...)` их не различает.
fn null_as_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Действующее предписание по дому.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prescription {
    /// Предписание по такому же нарушению, что и обращение.
    #[serde(default, deserialize_with = "null_as_default")]
    pub same: bool,
    pub deadline: NaiveDate,
}

/// Что известно о доме и заявителе, кроме самого обращения.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreContext {
    /// Сколько ещё жильцов жаловались на дом за 90 дней.
    #[serde(deserialize_with = "null_as_default")]
    pub other_applicants: i32,
    /// Заявитель уже обращался по этому дому.
    #[serde(deserialize_with = "null_as_default")]
    pub repeat_applicant: bool,
    pub prescription: Option<Prescription>,
    /// Контрольное мероприятие уже назначено: срок проверки выполнен и в приоритете не участвует.
    #[serde(deserialize_with = "null_as_default")]
    pub inspection_planned: bool,
    /// Рейтинг управляющей компании, 0–100.
    pub uk_rating: Option<i32>,
    /// Поправка инспектора к баллу.
    #[serde(deserialize_with = "null_as_default")]
    pub manual: i32,
}

/// Одна причина приоритета. `code`: severity, season, perishable, norm, reply, inspect, others, prescription,
/// repeat, rating, manual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub code: String,
    pub text: String,
    pub points: i32,
}

/// Результат [`score`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub score: i32,
    pub severity: i32,
    pub severity_label: String,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    pub days_left: i32,
    /// Срок инспектора: к этой дате нужно организовать контрольное мероприятие, см. [`ProblemTypes::inspect_due`].
    pub inspect_due: NaiveDate,
    /// Дней до срока инспектора; отрицательное — срок вышел.
    pub inspect_days_left: i32,
    pub age_days: i32,
    /// На сколько дней просрочен норматив устранения; `None` — не просрочен или норматива нет.
    pub norm_overdue_days: Option<i32>,
    /// Причины по убыванию баллов.
    pub reasons: Vec<Reason>,
}

fn clamp(n: i64) -> i32 {
    n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn days_word(n: i64) -> &'static str {
    let (a, b) = (n.abs() % 100, n.abs() % 10);
    if 10 < a && a < 20 {
        "дней"
    } else if b == 1 {
        "день"
    } else if 1 < b && b < 5 {
        "дня"
    } else {
        "дней"
    }
}

/// «1 день», «3 дня», «11 дней».
fn days(n: i64) -> String {
    format!("{n} {}", days_word(n))
}

/// Срок норматива: «1 сутки», «5 суток».
fn norm_days(n: i64) -> String {
    format!(
        "{n} {}",
        if days_word(n) == "день" {
            "сутки"
        } else {
            "суток"
        }
    )
}

fn residents(n: i64) -> &'static str {
    let (a, b) = (n.rem_euclid(100), n.rem_euclid(10));
    if b == 1 && a != 11 {
        "жилец"
    } else if 1 < b && b < 5 && !(10 < a && a < 20) {
        "жильца"
    } else {
        "жильцов"
    }
}

/// Балл обращения на день `today` и причины, из которых он сложился.
pub fn score(
    problem: &Problem,
    appeal_date: NaiveDate,
    today: NaiveDate,
    ctx: &ScoreContext,
    types: &ProblemTypes,
) -> Score {
    let w = types.weights();
    let mut reasons: Vec<Reason> = Vec::new();
    let mut add = |code: &str, text: String, points: i64| {
        if points != 0 {
            reasons.push(Reason {
                code: code.to_string(),
                text,
                points: clamp(points),
            });
        }
    };

    // 1. тяжесть
    let mut severity = problem.severity;
    let season_now = in_season(problem.season, today.month());
    if season_now && let Some(seasonal) = problem.severity_in_season {
        severity = severity.max(seasonal);
    }
    let severity_label = types.severity_label(severity);
    let severity_points = w.severity.get(&severity).copied().unwrap_or(0);
    add(
        "severity",
        format!("{}: {severity_label}", problem.label),
        severity_points.into(),
    );
    if season_now {
        add(
            "season",
            "Сейчас сезон, когда эта проблема опаснее всего".into(),
            w.in_season.into(),
        );
    }
    if problem.perishable {
        add(
            "perishable",
            "Позже нарушение будет не зафиксировать".into(),
            w.perishable.into(),
        );
    }

    // 2. нормативный срок устранения
    let age = (today - appeal_date).num_days();
    let mut norm_overdue = None;
    if let Some(norm) = problem.norm_days.map(i64::from) {
        let overdue = age - norm;
        norm_overdue = Some(overdue);
        if overdue > 0 {
            let norm = if norm == 0 {
                "немедленно".to_string()
            } else {
                norm_days(norm)
            };
            let note = if problem.norm_verified {
                ""
            } else {
                " (срок рабочий, в документе прямо не назван)"
            };
            let points =
                i64::from(w.norm_overdue_base) + i64::from(w.norm_overdue_per_day) * overdue;
            add(
                "norm",
                format!(
                    "Норматив устранения — {norm}, с обращения прошло {}{note}",
                    days(age)
                ),
                points.min(w.norm_overdue_max.into()),
            );
        }
    }

    // 3. срок ответа заявителю
    let days_left = i64::from(types.cfg().reply_days) - age;
    if days_left < 0 {
        add(
            "reply",
            format!("Срок ответа заявителю вышел {} назад", days(-days_left)),
            w.reply_overdue.into(),
        );
    } else if days_left <= 3 {
        let text = if days_left == 0 {
            "Срок ответа заявителю истекает сегодня".to_string()
        } else {
            format!("До срока ответа заявителю {}", days(days_left))
        };
        add("reply", text, w.reply_3_days.into());
    } else if days_left <= 7 {
        add(
            "reply",
            format!("До срока ответа заявителю {}", days(days_left)),
            w.reply_7_days.into(),
        );
    } else if days_left <= 14 {
        add(
            "reply",
            format!("До срока ответа заявителю {}", days(days_left)),
            w.reply_14_days.into(),
        );
    }

    // 3а. срок инспектора: к нему нужно организовать контрольное мероприятие; назначено — срок выполнен
    let inspect_due = types.inspect_due(problem, appeal_date);
    let inspect_left = (inspect_due - today).num_days();
    if !ctx.inspection_planned {
        if inspect_left < 0 {
            add(
                "inspect",
                format!("Срок проверки вышел {} дн. назад", -inspect_left),
                w.inspect_overdue.into(),
            );
        } else if inspect_left <= 3 {
            let text = if inspect_left == 0 {
                "Срок проверки истекает сегодня".to_string()
            } else {
                format!("Срок проверки через {inspect_left} дн.")
            };
            add("inspect", text, w.inspect_3_days.into());
        } else if inspect_left <= 7 {
            add(
                "inspect",
                format!("Срок проверки через {inspect_left} дн."),
                w.inspect_7_days.into(),
            );
        }
    }

    // 4. история дома
    let others = i64::from(ctx.other_applicants);
    if others != 0 {
        add(
            "others",
            format!(
                "На дом за 90 дней жалуются ещё {others} {}",
                residents(others)
            ),
            (i64::from(w.other_applicant) * others).min(w.other_applicants_max.into()),
        );
    }
    if let Some(pr) = &ctx.prescription {
        let dl = fmt_date(pr.deadline);
        if pr.same {
            add(
                "prescription",
                format!("По дому действует предписание по такому же нарушению, срок до {dl}"),
                w.prescription_same.into(),
            );
        } else {
            add(
                "prescription",
                format!("По дому действует предписание, срок до {dl}"),
                w.prescription_other.into(),
            );
        }
    }
    if ctx.repeat_applicant {
        add(
            "repeat",
            "Заявитель обращается по этому дому повторно".into(),
            w.repeat_applicant.into(),
        );
    }
    if let Some(rating) = ctx.uk_rating
        && rating < w.low_rating_threshold
    {
        add(
            "rating",
            format!("У управляющей компании низкий рейтинг: {rating} из 100"),
            w.low_rating.into(),
        );
    }
    if ctx.manual != 0 {
        add(
            "manual",
            "Приоритет изменён инспектором".into(),
            ctx.manual.into(),
        );
    }

    let total: i64 = reasons.iter().map(|r| i64::from(r.points)).sum();
    reasons.sort_by_key(|r| std::cmp::Reverse(r.points)); // сортировка устойчивая: при равных баллах порядок прежний
    Score {
        score: clamp(total),
        severity,
        severity_label: severity_label.to_string(),
        days_left: clamp(days_left),
        inspect_due,
        inspect_days_left: clamp(inspect_left),
        age_days: clamp(age),
        norm_overdue_days: norm_overdue.filter(|&d| d > 0).map(clamp),
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(days(1), "1 день");
        assert_eq!(days(3), "3 дня");
        assert_eq!(days(11), "11 дней");
        assert_eq!(days(21), "21 день");
        assert_eq!(days(-2), "-2 дня");
        assert_eq!(days(112), "112 дней");
        assert_eq!(norm_days(1), "1 сутки");
        assert_eq!(norm_days(7), "7 суток");
        assert_eq!(norm_days(2), "2 суток");
        assert_eq!(residents(1), "жилец");
        assert_eq!(residents(3), "жильца");
        assert_eq!(residents(11), "жильцов");
        assert_eq!(residents(13), "жильцов");
        assert_eq!(residents(21), "жилец");
        assert_eq!(residents(6), "жильцов");
    }
}
