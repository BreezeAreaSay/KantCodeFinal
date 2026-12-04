//! Одна строка «почему» в очереди и один следующий шаг в карточке обращения.
//!
//! Чистые функции: на вход уже посчитанное состояние обращения, на выход текст для инспектора.
//! Правила, их порядок и тексты — docs/api.md, раздел «Вторая версия».

use std::sync::LazyLock;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::pycompat::{PyRegex, rx, split_ws};

/// Запрос в УК отправлен, ответа ещё нет: второй запрос по той же проблеме в этом доме не нужен.
pub const UK_PENDING: [&str; 2] = ["ждём ответ", "ответа нет, срок вышел"];

static ORG_FORM: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(?:ООО|АО|ОАО|ЗАО|МУП|МП)\b\s*"));

/// Дата без года: «19.11»; даты нет — «—».
pub fn ddmm(d: Option<NaiveDate>) -> String {
    match d {
        Some(d) => format!("{:02}.{:02}", d.day(), d.month()),
        None => "—".to_string(),
    }
}

/// `ООО "УК "БалтДом"` -> `УК БалтДом`: без организационной формы и кавычек внутри.
pub fn uk_short_name(name: &str) -> String {
    let unquoted = name.replace(['«', '»', '"', '\'', '“', '”', '„'], " ");
    let s = split_ws(&unquoted).collect::<Vec<_>>().join(" ");
    ORG_FORM.sub(&s, "").into_owned()
}

/// Что это за строка под адресом в очереди.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BriefKind {
    /// Что уже сделано: проверка назначена, запрос отправлен, УК ответила.
    State,
    /// На что обратить внимание: нет дома, нет УК, по дому уже есть запрос.
    Flag,
    /// Причина приоритета.
    Reason,
}

impl BriefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BriefKind::State => "state",
            BriefKind::Flag => "flag",
            BriefKind::Reason => "reason",
        }
    }
}

/// Строка «почему» под адресом в очереди.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub kind: BriefKind,
    pub text: String,
}

/// Строка очереди, насколько она нужна для [`brief`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BriefRow<'a> {
    /// Статус дорожки УК, как в базе: «нет запроса», «ждём ответ» и т. д.
    pub uk_status: &'a str,
    pub uk_due: Option<NaiveDate>,
    pub knm_date: Option<NaiveDate>,
    /// Обращение привязано к дому.
    pub has_house: bool,
    /// У дома есть управляющая компания.
    pub has_uk: bool,
    /// Тексты причин приоритета в том порядке, в каком они лежат в `reasons`.
    pub reasons: &'a [&'a str],
}

/// `sent` — день последнего запроса в УК; `house_pending` — по дому уже ждут ответ УК по другому открытому
/// обращению с тем же типом проблемы. Берётся первое подходящее правило.
pub fn brief(row: &BriefRow<'_>, sent: Option<NaiveDate>, house_pending: bool) -> Brief {
    let state = |text: String| Brief {
        kind: BriefKind::State,
        text,
    };
    let flag = |text: &str| Brief {
        kind: BriefKind::Flag,
        text: text.to_string(),
    };
    let uk = row.uk_status;
    if row.knm_date.is_some() {
        return state(format!("Проверка назначена на {}", ddmm(row.knm_date)));
    }
    if uk == "ответа нет, срок вышел" {
        return state(format!("УК не ответила в срок (до {})", ddmm(row.uk_due)));
    }
    if uk == "ждём ответ" {
        return state(format!(
            "Запрос в УК отправлен {} · ждём до {}",
            ddmm(sent),
            ddmm(row.uk_due)
        ));
    }
    if uk == "устранено" || uk == "не устранено" {
        return state(format!("УК ответила: {uk}"));
    }
    if uk == "письмо направлено" {
        return state("В УК направлено информационное письмо".to_string());
    }
    if !row.has_house {
        return flag("Номер дома не указан");
    }
    if !row.has_uk {
        return flag("Управляющая компания не найдена");
    }
    if house_pending {
        return flag("По дому уже отправлен запрос в УК");
    }
    // вторая причина, а если она одна — первая: первая почти всегда повторяет тип проблемы
    let text = row.reasons.get(1).or(row.reasons.first()).copied();
    Brief {
        kind: BriefKind::Reason,
        text: text.unwrap_or("").to_string(),
    }
}

/// Цепочка «контрольное мероприятие → предписание → проверка исполнения», как её считает сервер.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Chain<'a> {
    /// Статус из `appeal_state.chain_status`: «нет», «нарушений нет», «нужно предписание», «предписание действует»,
    /// «устранено», «не исполнено».
    pub status: &'a str,
    /// Номер действующего предписания.
    pub number: Option<&'a str>,
    /// Срок исполнения действующего предписания.
    pub deadline: Option<NaiveDate>,
    /// День проверки исполнения.
    pub check: Option<NaiveDate>,
}

/// Строка очереди для обращения на цепочке предписания; `None` — цепочки нет. Назначенная, но ещё не проведённая
/// проверка важнее: её строка выводится раньше (см. [`brief`]), поэтому вызывающий берёт эту строку, только когда
/// `knm_date` пуст.
pub fn chain_brief(chain: &Chain<'_>) -> Option<Brief> {
    let state = |text: String| Brief {
        kind: BriefKind::State,
        text,
    };
    Some(match chain.status {
        "нужно предписание" => state("Нарушение выявлено · выдать предписание".to_string()),
        "не исполнено" => state("Предписание не исполнено · выдать новое".to_string()),
        "предписание действует" => state(format!(
            "Предписание до {} · проверка {}",
            ddmm(chain.deadline),
            ddmm(chain.check.or(chain.deadline))
        )),
        "нарушений нет" => state("Нарушений не выявлено · ответить заявителю".to_string()),
        "устранено" => state("Предписание исполнено · ответить заявителю".to_string()),
        _ => return None,
    })
}

/// Шаг по цепочке КНМ и предписания; `None` — цепочки нет и шаг выбирает [`next_step`]. Берётся до [`next_step`]:
/// после итога проверки статусы УК уже ничего не говорят о том, что делать дальше.
pub fn chain_step(
    chain: &Chain<'_>,
    knm_date: Option<NaiveDate>,
    today: NaiveDate,
    reply_due: NaiveDate,
) -> Option<NextStep> {
    let step = |code: &str, title: &str, why: String| NextStep {
        code: code.to_string(),
        title: title.to_string(),
        why,
    };
    let number = chain
        .number
        .map(|n| format!(" № {n}"))
        .unwrap_or_default();
    if let Some(date) = knm_date.filter(|&d| d <= today) {
        return Some(step(
            "knm_done",
            "Отметить итог проверки",
            format!(
                "Проверка была назначена на {}: отметьте, выявлено ли нарушение.",
                ddmm(Some(date))
            ),
        ));
    }
    Some(match chain.status {
        "нужно предписание" => step(
            "prescription_issue",
            "Выдать предписание",
            "Проверка нашла нарушение: выдайте предписание со сроком исполнения.".to_string(),
        ),
        "не исполнено" => step(
            "prescription_issue",
            "Выдать предписание",
            format!("Предписание{number} не исполнено: выдайте новое с новым сроком."),
        ),
        "предписание действует" => {
            let check = chain.check.or(chain.deadline);
            let late = check.is_some_and(|d| d < today);
            step(
                "prescription_check",
                &format!("Проверить исполнение до {}", ddmm(check)),
                format!(
                    "Предписание{number}, срок исполнения — до {}.{}",
                    ddmm(chain.deadline),
                    if late { " Срок проверки вышел." } else { "" }
                ),
            )
        }
        "нарушений нет" => step(
            "citizen_answer",
            "Ответить заявителю",
            format!(
                "Проверка не выявила нарушений. Срок ответа — до {}.",
                ddmm(Some(reply_due))
            ),
        ),
        "устранено" => step(
            "citizen_answer",
            "Ответить заявителю",
            format!(
                "Предписание{number} исполнено, нарушение устранено. Срок ответа — до {}.",
                ddmm(Some(reply_due))
            ),
        ),
        _ => return None,
    })
}

/// Другое открытое обращение того же дома, насколько оно нужно для выбора шага.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Related<'a> {
    pub id: i64,
    /// Тип проблемы совпадает с типом обращения, чью карточку смотрят.
    pub same_problem: bool,
    pub uk_status: &'a str,
}

/// Первое из открытых обращений дома, по которому уже ждут ответ УК по такой же проблеме: его место в списке.
pub fn pending_same(related: &[Related<'_>]) -> Option<usize> {
    related
        .iter()
        .position(|o| o.same_problem && UK_PENDING.contains(&o.uk_status))
}

/// Состояние обращения, насколько оно нужно для [`next_step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepState<'a> {
    pub uk_status: &'a str,
    pub citizen_status: &'a str,
    pub uk_due: Option<NaiveDate>,
    pub knm_date: Option<NaiveDate>,
}

/// Следующий шаг по обращению. `code`: closed, uk_answered, knm_planned, choose_uk, citizen_answer, uk_request,
/// knm_done, prescription_issue, prescription_check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextStep {
    pub code: String,
    pub title: String,
    pub why: String,
}

/// Главная кнопка карточки открытого обращения. `uk_name` — название управляющей компании дома или `None`,
/// если её нет; `related` — другие открытые обращения дома от большего балла к меньшему.
pub fn next_step(
    state: &StepState<'_>,
    uk_name: Option<&str>,
    related: &[Related<'_>],
    reply_due: NaiveDate,
) -> NextStep {
    let step = |code: &str, title: &str, why: String| NextStep {
        code: code.to_string(),
        title: title.to_string(),
        why,
    };
    let (st, knm) = (state.uk_status, state.knm_date);
    if state.citizen_status == "итоговый ответ" {
        return step(
            "closed",
            "Закрыть обращение",
            "Итоговый ответ заявителю отправлен.".to_string(),
        );
    }
    if st == "ждём ответ" {
        return step(
            "uk_answered",
            "Отметить ответ управляющей компании",
            format!("Запрос отправлен, срок ответа — до {}.", ddmm(state.uk_due)),
        );
    }
    if st == "ответа нет, срок вышел" && knm.is_none() {
        return step(
            "knm_planned",
            "Назначить проверку",
            format!(
                "УК не ответила на запрос в срок (до {}).",
                ddmm(state.uk_due)
            ),
        );
    }
    if st == "не устранено" && knm.is_none() {
        return step(
            "knm_planned",
            "Назначить проверку",
            "УК сообщила, что нарушение не устранено.".to_string(),
        );
    }
    if st == "нет запроса" {
        let Some(uk_name) = uk_name else {
            return step(
                "choose_uk",
                "Выбрать управляющую компанию",
                "В реестре лицензий управляющая компания дома не найдена.".to_string(),
            );
        };
        if let Some(i) = pending_same(related) {
            return step(
                "citizen_answer",
                "Ответить заявителю",
                format!(
                    "По дому уже отправлен запрос в УК по такой же проблеме (обращение № {}): второй запрос не нужен.",
                    related[i].id
                ),
            );
        }
        return step(
            "uk_request",
            &format!(
                "Запросить управляющую компанию «{}»",
                uk_short_name(uk_name)
            ),
            "Письмо готово: без имени и телефона заявителя. Ответ — три рабочих дня.".to_string(),
        );
    }
    step(
        "citizen_answer",
        "Ответить заявителю",
        format!("Срок ответа — до {}.", ddmm(Some(reply_due))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Option<NaiveDate> {
        Some(s.parse().expect("дата"))
    }

    fn row<'a>(uk_status: &'a str, reasons: &'a [&'a str]) -> BriefRow<'a> {
        BriefRow {
            uk_status,
            uk_due: None,
            knm_date: None,
            has_house: true,
            has_uk: true,
            reasons,
        }
    }

    #[test]
    fn short_names() {
        assert_eq!(uk_short_name("ООО \"УК \"БалтДом\""), "УК БалтДом");
        assert_eq!(uk_short_name("ООО «УКЛР»"), "УКЛР");
        assert_eq!(uk_short_name("МУП  „ЖЭУ № 7“"), "ЖЭУ № 7");
        // организационная форма — только отдельным словом в начале
        assert_eq!(uk_short_name("ОООУК Дом"), "ОООУК Дом");
        assert_eq!(uk_short_name("УК ООО Дом"), "УК ООО Дом");
        assert_eq!(uk_short_name("АО"), "");
        assert_eq!(uk_short_name(""), "");
    }

    #[test]
    fn brief_rules_in_order() {
        let reasons = ["Нет отопления: авария", "До срока ответа 2 дня"];
        let state = |text: &str| Brief {
            kind: BriefKind::State,
            text: text.to_string(),
        };
        let flag = |text: &str| Brief {
            kind: BriefKind::Flag,
            text: text.to_string(),
        };
        // проверка важнее любого статуса УК
        let mut r = row("ждём ответ", &reasons);
        r.knm_date = d("2026-11-24");
        assert_eq!(brief(&r, None, true), state("Проверка назначена на 24.11"));
        let mut r = row("ответа нет, срок вышел", &reasons);
        r.uk_due = d("2026-11-12");
        assert_eq!(
            brief(&r, d("2026-11-07"), false),
            state("УК не ответила в срок (до 12.11)")
        );
        let mut r = row("ждём ответ", &reasons);
        r.uk_due = d("2026-11-19");
        assert_eq!(
            brief(&r, d("2026-11-14"), false),
            state("Запрос в УК отправлен 14.11 · ждём до 19.11")
        );
        assert_eq!(
            brief(&r, None, false),
            state("Запрос в УК отправлен — · ждём до 19.11")
        );
        assert_eq!(
            brief(&row("устранено", &reasons), None, false),
            state("УК ответила: устранено")
        );
        assert_eq!(
            brief(&row("не устранено", &reasons), None, false),
            state("УК ответила: не устранено")
        );
        assert_eq!(
            brief(&row("письмо направлено", &reasons), None, true),
            state("В УК направлено информационное письмо")
        );
        let mut r = row("нет запроса", &reasons);
        r.has_house = false;
        r.has_uk = false;
        assert_eq!(brief(&r, None, true), flag("Номер дома не указан"));
        r.has_house = true;
        assert_eq!(
            brief(&r, None, true),
            flag("Управляющая компания не найдена")
        );
        r.has_uk = true;
        assert_eq!(
            brief(&r, None, true),
            flag("По дому уже отправлен запрос в УК")
        );
        let reason = |text: &str| Brief {
            kind: BriefKind::Reason,
            text: text.to_string(),
        };
        assert_eq!(brief(&r, None, false), reason("До срока ответа 2 дня"));
        assert_eq!(
            brief(&row("нет запроса", &reasons[..1]), None, false),
            reason("Нет отопления: авария")
        );
        assert_eq!(brief(&row("нет запроса", &[]), None, false), reason(""));
    }

    #[test]
    fn next_step_rules_in_order() {
        let due = "2026-11-19".parse().expect("дата");
        let st = |uk_status: &'static str, citizen_status: &'static str| StepState {
            uk_status,
            citizen_status,
            uk_due: d("2026-11-20"),
            knm_date: None,
        };
        let related = [
            Related {
                id: 7,
                same_problem: false,
                uk_status: "ждём ответ",
            },
            Related {
                id: 8,
                same_problem: true,
                uk_status: "ответа нет, срок вышел",
            },
            Related {
                id: 9,
                same_problem: true,
                uk_status: "ждём ответ",
            },
        ];
        assert_eq!(pending_same(&related), Some(1));
        assert_eq!(pending_same(&related[..1]), None);

        let s = next_step(&st("ждём ответ", "итоговый ответ"), None, &[], due);
        assert_eq!(
            (s.code.as_str(), s.title.as_str()),
            ("closed", "Закрыть обращение")
        );
        let s = next_step(&st("ждём ответ", "нет ответа"), None, &[], due);
        assert_eq!(s.code, "uk_answered");
        assert_eq!(s.why, "Запрос отправлен, срок ответа — до 20.11.");
        let s = next_step(&st("ответа нет, срок вышел", "нет ответа"), None, &[], due);
        assert_eq!(s.code, "knm_planned");
        assert_eq!(s.why, "УК не ответила на запрос в срок (до 20.11).");
        let s = next_step(&st("не устранено", "промежуточный ответ"), None, &[], due);
        assert_eq!(s.why, "УК сообщила, что нарушение не устранено.");
        // проверка уже назначена — остаётся ответить заявителю
        let mut with_knm = st("не устранено", "нет ответа");
        with_knm.knm_date = d("2026-11-25");
        let s = next_step(&with_knm, Some("ООО \"Дом\""), &related, due);
        assert_eq!(s.code, "citizen_answer");
        assert_eq!(s.why, "Срок ответа — до 19.11.");

        let s = next_step(&st("нет запроса", "нет ответа"), None, &related, due);
        assert_eq!(s.code, "choose_uk");
        let s = next_step(
            &st("нет запроса", "нет ответа"),
            Some("ООО \"Дом\""),
            &related,
            due,
        );
        assert_eq!(s.code, "citizen_answer");
        assert_eq!(
            s.why,
            "По дому уже отправлен запрос в УК по такой же проблеме (обращение № 8): второй запрос не нужен."
        );
        let s = next_step(
            &st("нет запроса", "нет ответа"),
            Some("ООО \"УК \"БалтДом\""),
            &related[..1],
            due,
        );
        assert_eq!(s.code, "uk_request");
        assert_eq!(s.title, "Запросить управляющую компанию «УК БалтДом»");
        let s = next_step(&st("письмо направлено", "нет ответа"), None, &[], due);
        assert_eq!(s.code, "citizen_answer");
        let s = next_step(&st("устранено", "нет ответа"), None, &[], due);
        assert_eq!(s.code, "citizen_answer");
    }

    #[test]
    fn chain_leads_the_inspector() {
        let today = d("2026-11-17").unwrap();
        let reply = d("2026-12-17").unwrap();
        let chain = |status, check: Option<&str>| Chain {
            status,
            number: Some("12"),
            deadline: d("2026-11-25"),
            check: check.and_then(d),
        };
        // нет цепочки — шаг выбирает next_step
        assert_eq!(chain_step(&chain("нет", None), None, today, reply), None);
        assert_eq!(chain_brief(&chain("нет", None)), None);
        // проверка назначена на будущее: шага по цепочке ещё нет
        assert_eq!(chain_step(&chain("нет", None), d("2026-11-20"), today, reply), None);
        // день проверки наступил — отметить итог
        let s = chain_step(&chain("нет", None), d("2026-11-17"), today, reply).unwrap();
        assert_eq!((s.code.as_str(), s.title.as_str()), ("knm_done", "Отметить итог проверки"));
        let s = chain_step(&chain("нужно предписание", None), None, today, reply).unwrap();
        assert_eq!((s.code.as_str(), s.title.as_str()), ("prescription_issue", "Выдать предписание"));
        let s = chain_step(&chain("не исполнено", None), None, today, reply).unwrap();
        assert_eq!(s.code, "prescription_issue");
        assert_eq!(s.why, "Предписание № 12 не исполнено: выдайте новое с новым сроком.");
        let s = chain_step(&chain("предписание действует", Some("2026-11-26")), None, today, reply).unwrap();
        assert_eq!((s.code.as_str(), s.title.as_str()), ("prescription_check", "Проверить исполнение до 26.11"));
        assert_eq!(s.why, "Предписание № 12, срок исполнения — до 25.11.");
        // день проверки без отдельной даты равен сроку; вышел — напоминание
        let late = chain_step(&chain("предписание действует", None), None, d("2026-11-30").unwrap(), reply).unwrap();
        assert_eq!(late.title, "Проверить исполнение до 25.11");
        assert!(late.why.ends_with("Срок проверки вышел."));
        for status in ["нарушений нет", "устранено"] {
            let s = chain_step(&chain(status, None), None, today, reply).unwrap();
            assert_eq!((s.code.as_str(), s.title.as_str()), ("citizen_answer", "Ответить заявителю"));
        }
        assert_eq!(
            chain_brief(&chain("предписание действует", Some("2026-11-26"))).unwrap().text,
            "Предписание до 25.11 · проверка 26.11"
        );
        assert_eq!(chain_brief(&chain("не исполнено", None)).unwrap().kind, BriefKind::State);
    }

    #[test]
    fn dates_without_year() {
        assert_eq!(ddmm(d("2026-01-05")), "05.01");
        assert_eq!(ddmm(None), "—");
    }
}
