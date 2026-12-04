//! Состояние приложения: пул соединений, правила типов проблем и настройки. Между запросами сервер ничего
//! не хранит: всё лежит в базе.

use std::sync::Arc;

use chrono::{Days, NaiveDate};
use deadpool_postgres::Pool;
use inspector_domain::ProblemTypes;
use inspector_dto::{CitizenStatus, EventType, Severity, UkStatus};

use crate::error::{ApiError, ApiResult};
use crate::settings::Settings;

pub struct App {
    pub pool: Pool,
    pub types: ProblemTypes,
    pub settings: Settings,
}

pub type AppState = Arc<App>;

/// Действующие предписания: по ним идут проверки и подсказки.
pub const ACTIVE_PRESCRIPTION: [&str; 2] = ["действует", "срок истёк, проверка не проведена"];

impl App {
    /// Название типа проблемы; у обращений без своего типа — тема.
    pub fn problem_label(&self, code: Option<&str>, subsubject: Option<&str>) -> String {
        match code.and_then(|code| self.types.by_code(code)) {
            Some(problem) => problem.label.clone(),
            None => subsubject
                .filter(|s| !s.is_empty())
                .unwrap_or("Иное")
                .to_string(),
        }
    }

    /// Один ли тип проблемы у двух обращений. У обращений без своего типа (код `topic`) типом служит тема.
    pub fn same_problem(
        &self,
        a: (Option<&str>, Option<&str>),
        b: (Option<&str>, Option<&str>),
    ) -> bool {
        a.0 == b.0 && self.problem_label(a.0, a.1) == self.problem_label(b.0, b.1)
    }

    /// Срок ответа заявителю.
    pub fn reply_due(&self, received: NaiveDate) -> NaiveDate {
        plus_days(received, i64::from(self.types.cfg().reply_days))
    }

    /// Срок инспектора обращения: к этой дате нужно организовать контрольное мероприятие. Берётся из состояния;
    /// если там пусто (строка посчитана до появления срока), считается по правилам из конфига.
    pub fn inspect_due(
        &self,
        stored: Option<NaiveDate>,
        received: NaiveDate,
        code: Option<&str>,
        subsubject: Option<&str>,
    ) -> NaiveDate {
        stored.unwrap_or_else(|| {
            let problem = self
                .types
                .describe(code.unwrap_or(""), subsubject.unwrap_or(""));
            self.types.inspect_due(&problem, received)
        })
    }

    pub fn severity(&self, severity: i32) -> ApiResult<(Severity, String)> {
        let label = self.types.severity_labels().get(&severity);
        match (u8::try_from(severity), label) {
            (Ok(value), Some(label)) => Ok((Severity(value), label.clone())),
            _ => Err(ApiError::internal(format!(
                "В базе тяжесть {severity}, которой нет в config/problem_types.json"
            ))),
        }
    }
}

/// Дата через `days` дней (или раньше, если число отрицательное); за пределами календаря — крайняя дата.
pub fn plus_days(date: NaiveDate, days: i64) -> NaiveDate {
    let shifted = if days >= 0 {
        date.checked_add_days(Days::new(days.unsigned_abs()))
    } else {
        date.checked_sub_days(Days::new(days.unsigned_abs()))
    };
    shifted.unwrap_or(if days >= 0 {
        NaiveDate::MAX
    } else {
        NaiveDate::MIN
    })
}

/// «20.11.2026».
pub fn ddmmyyyy(date: NaiveDate) -> String {
    date.format("%d.%m.%Y").to_string()
}

pub fn uk_status(raw: &str) -> ApiResult<UkStatus> {
    raw.parse()
        .map_err(|_| ApiError::internal(format!("В базе неизвестный статус УК: «{raw}»")))
}

pub fn citizen_status(raw: &str) -> ApiResult<CitizenStatus> {
    raw.parse()
        .map_err(|_| ApiError::internal(format!("В базе неизвестный статус заявителя: «{raw}»")))
}

/// Название действия для журнала и ленты дома.
pub fn event_title(kind: EventType) -> &'static str {
    match kind {
        EventType::UkRequestSent => "Запрос в УК отправлен",
        EventType::UkLetterSent => "В УК направлено информационное письмо",
        EventType::UkAnswered => "УК ответила",
        EventType::CitizenAnswered => "Ответ заявителю отправлен",
        EventType::KnmPlanned => "Назначено контрольное мероприятие",
        EventType::PriorityAdjusted => "Приоритет изменён вручную",
        EventType::ProblemChanged => "Тип проблемы изменён",
        EventType::Assigned => "Передано другому специалисту",
        EventType::Closed => "Обращение закрыто",
        EventType::Reopened => "Обращение возвращено в работу",
        EventType::OmsuRequestSent => "Запрос в администрацию отправлен",
        EventType::AnswerReceived => "Ответ на запрос получен",
        EventType::HandedOver => "Передано инспектору",
        EventType::KnmDone => "Итог контрольного мероприятия",
        EventType::PrescriptionIssued => "Выдано предписание",
        EventType::PrescriptionChecked => "Проверка исполнения предписания",
    }
}

/// `round(x, 1)` из Python: до десятых, ровно половина — к чётной цифре.
pub fn round1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}
