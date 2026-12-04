//! `GET /api/deadlines`: все сроки одним списком — ответы, сроки организации проверки, проверки, предписания.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, HouseId, InspectorId};

wire_enum! {
    label;
    /// Вид срока.
    pub enum DeadlineKind {
        /// Срок ответа заявителю по обращению.
        CitizenReply = "ответ заявителю",
        /// Срок ответа управляющей компании на запрос.
        UkAnswer = "ответ УК",
        /// Срок инспектора: к этой дате нужно организовать контрольное мероприятие. Считается от поступления
        /// по срочности (5, 10, 20 и 25 дней) и не бывает позже срока ответа заявителю минус 5 дней;
        /// после назначения мероприятия (`knm_date`) срок из списка уходит.
        OrganizeInspection = "организовать проверку",
        /// Назначенное по обращению контрольное мероприятие.
        Knm = "контрольное мероприятие",
        /// Срок исполнения предписания.
        PrescriptionDeadline = "срок предписания",
        /// Проверка исполнения предписания.
        PrescriptionCheck = "проверка предписания",
    }
}

/// Один срок. У сроков по обращению есть `appeal_id`, у сроков по предписанию —
/// `prescription_id`, `house_id` и `demo`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeadlineItem {
    /// Дата срока.
    pub date: NaiveDate,
    /// Вид срока.
    pub kind: DeadlineKind,
    /// Номер обращения.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
    /// Номер предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescription_id: Option<String>,
    /// Дом предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_id: Option<HouseId>,
    /// Адрес: из обращения или дома предписания.
    pub address: Option<String>,
    /// Кто ведёт: номер инспектора.
    pub assignee: Option<InspectorId>,
    /// Тип проблемы у обращения или вид нарушения у предписания.
    pub title: Option<String>,
    /// Демонстрационные данные: только у предписаний.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo: Option<bool>,
    /// Срок раньше «сегодня».
    pub overdue: bool,
    /// Дней до срока; отрицательное — срок прошёл.
    pub days: i32,
}

/// Ответ `GET /api/deadlines`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeadlinesResponse {
    /// «Сегодня» прототипа.
    pub today: NaiveDate,
    /// До какого дня включительно собраны сроки.
    pub until: NaiveDate,
    /// Сколько сроков всего (в `items` их может быть меньше из-за `limit`).
    pub total: i64,
    /// Сколько из них просрочено.
    pub overdue: i64,
    /// Сроки по дате, от ранних к поздним.
    pub items: Vec<DeadlineItem>,
}

/// Параметры `GET /api/deadlines`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeadlinesQuery {
    /// На сколько дней вперёд: по умолчанию 14.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<i32>,
    /// Только сроки этого специалиста.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<InspectorId>,
    /// Сколько сроков вернуть: по умолчанию 1000, не больше 5000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}
