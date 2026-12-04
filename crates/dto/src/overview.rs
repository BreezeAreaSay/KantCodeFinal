//! `GET /api/overview`: всё для экрана «Мой день» одним запросом. Вторая версия.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, Counts, HouseId, InspectorId};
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
    /// План на сегодня: сделанное сегодня и дела, которые нельзя отложить, по порядку.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan: Vec<PlanItem>,
    /// Сколько открытых обращений специалиста не попало в план.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub plan_rest: i64,
    /// Открытые обращения специалиста с координатами дома — точки на карте.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub map: Vec<MapPoint>,
    /// Координаты горячих домов (`hot_houses`), у которых они есть.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hot_points: Vec<HotPoint>,
    /// Обращения без запроса в УК, которые можно закрыть одним письмом: одна компания или один дом.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batches: Vec<Batch>,
    /// Сроки специалиста на семь дней после сегодня, по дням.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub week: Vec<WeekDay>,
    /// Что произошло за вчера и сегодня.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Since>,
    /// Итог семи дней по действиям специалиста.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<WeekResult>,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// Дело в плане на сегодня.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanItem {
    /// Вид дела: шаг карточки (`uk_request`, `choose_uk`, `uk_answered`, `knm_planned`, `citizen_answer`, `closed`),
    /// `visits` — выезды дня; у сделанного — вид действия из журнала.
    pub code: String,
    /// «Запросить управляющую компанию «УЮТ»».
    pub title: String,
    /// «Нет отопления · ул. Кирова, д. 59».
    pub about: String,
    /// Почему сейчас: главная причина приоритета или пояснение шага.
    pub why: String,
    /// Обращение дела; у выездов его нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
    /// Тяжесть: 3 — авария, 2 — нет услуги, 1 — содержание, 0 — справка.
    pub severity: u8,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_left: Option<i32>,
    /// Сделано сегодня.
    #[serde(default)]
    pub done: bool,
}

/// Открытое обращение на карте.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapPoint {
    /// Обращение.
    pub appeal_id: AppealId,
    /// Тяжесть, как у дела.
    pub severity: u8,
    /// Широта дома.
    pub lat: f64,
    /// Долгота дома.
    pub lon: f64,
    /// Тип проблемы: «Нет отопления».
    #[serde(default)]
    pub label: String,
    /// Адрес из обращения.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    #[serde(default)]
    pub days_left: i32,
    /// Дом.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_id: Option<HouseId>,
}

/// Горячий дом на карте.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotPoint {
    /// Дом.
    pub house_id: HouseId,
    /// Широта.
    pub lat: f64,
    /// Долгота.
    pub lon: f64,
}

/// Несколько обращений, по которым хватит одного запроса.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    /// Название компании или адрес дома.
    pub title: String,
    /// Обращения, первое — с наибольшим баллом.
    pub appeal_ids: Vec<AppealId>,
    /// Разные адреса этих обращений.
    pub addresses: Vec<String>,
}

/// Сколько сроков в этот день.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeekDay {
    /// День.
    pub day: NaiveDate,
    /// Сроков в этот день.
    pub n: i64,
}

/// За вчера и сегодня.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Since {
    /// Новых обращений у специалиста.
    pub new_appeals: i64,
    /// Из них авария или угроза жизни.
    pub new_urgent: i64,
    /// Ответов УК отмечено по его обращениям.
    pub uk_answers: i64,
    /// Обращений передано ему.
    pub assigned: i64,
    /// Закрыто им.
    pub closed: i64,
}

/// Итог семи дней по действиям специалиста.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeekResult {
    /// Отмечено ответов УК.
    pub uk_answered: i64,
    /// Из них «устранено» — без проверки.
    pub uk_fixed: i64,
    /// Отправлено запросов в УК.
    pub uk_requests: i64,
    /// Назначено проверок.
    pub knm_planned: i64,
    /// Закрыто обращений.
    pub closed: i64,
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
