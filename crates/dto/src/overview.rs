//! `GET /api/overview`: всё для экрана «Мой день» одним запросом. Вторая версия.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{Counts, InspectorId};
use crate::deadlines::DeadlineItem;
use crate::house::HotHouse;
use crate::queue::QueueItem;

/// Ответ `GET /api/overview?assignee=`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    /// «Сегодня» прототипа.
    pub today: NaiveDate,
    /// Счётчики специалиста и общие.
    pub counts: OverviewCounts,
    /// Ближайший срок ответа заявителю среди открытых обращений специалиста без итогового ответа;
    /// может быть в прошлом.
    pub nearest_reply_due: Option<NaiveDate>,
    /// Первые пять строк очереди специалиста.
    pub take_now: Vec<QueueItem>,
    /// Выезды и сроки специалиста на сегодня.
    pub day: OverviewDay,
    /// Поступление обращений по дням за 30 дней.
    pub incoming: Incoming,
    /// Пять домов, где за 90 дней писали разные жильцы.
    pub hot_houses: Vec<HotHouse>,
}

/// Счётчики очереди: свои и по всем специалистам.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverviewCounts {
    /// По специалисту из `assignee`.
    pub mine: Counts,
    /// По всем специалистам.
    pub all: Counts,
}

/// День специалиста: считается по тем же правилам, что `/api/deadlines?assignee=` и `/api/visits?inspector=`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverviewDay {
    /// Выездов на сегодня.
    pub visits: i64,
    /// Длина круга по прямой, км; `null`, если порядок не посчитан.
    pub visits_km: Option<f64>,
    /// Сроков раньше сегодня.
    pub deadlines_overdue: i64,
    /// Сроков на сегодня.
    pub deadlines_today: i64,
    /// Сроков на завтра.
    pub deadlines_tomorrow: i64,
    /// Ближайший по дате срок не раньше сегодняшнего.
    pub next_deadline: Option<DeadlineItem>,
}

/// Обращения по темам жилищного надзора по дням за 30 дней, включая сегодня.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Incoming {
    /// Первый день.
    pub from: NaiveDate,
    /// Последний день — сегодня.
    pub to: NaiveDate,
    /// Всего за эти дни.
    pub total: i64,
    /// Всего за те же дни год назад.
    pub total_before: i64,
    /// По дням; дни без обращений приходят с нулём.
    pub days: Vec<IncomingDay>,
}

/// Поступление за один день.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IncomingDay {
    /// День.
    pub day: NaiveDate,
    /// Сколько обращений.
    pub n: i64,
    /// Сколько было в тот же день недели год назад (сдвиг на 364 дня).
    pub before: i64,
}

/// Параметры `GET /api/overview`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverviewQuery {
    /// Чей день. Обязателен.
    pub assignee: InspectorId,
}
