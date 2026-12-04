//! `GET /api/deadlines`: все сроки одним списком — ответы, сроки организации проверки, проверки, предписания.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, HouseId, InspectorId};

/// Вид срока. Неизвестные значения сохраняют совместимость со старым интерфейсом.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DeadlineKind {
    /// Ответ заявителю.
    #[serde(rename = "ответ заявителю")]
    CitizenReply,
    /// Ответ УК.
    #[serde(rename = "ответ УК")]
    UkAnswer,
    /// Срок организации контрольного мероприятия по обращению.
    #[serde(rename = "организовать проверку")]
    OrganizeInspection,
    /// Контрольное мероприятие.
    #[serde(rename = "контрольное мероприятие")]
    Knm,
    /// Срок предписания.
    #[serde(rename = "срок предписания")]
    PrescriptionDeadline,
    /// Проверка предписания.
    #[serde(rename = "проверка предписания")]
    PrescriptionCheck,
    /// Неизвестный вид.
    #[serde(other)]
    Unknown,
}
impl DeadlineKind {
    /// Известные виды в порядке отображения.
    pub const ALL: &'static [Self] = &[
        Self::CitizenReply,
        Self::UkAnswer,
        Self::OrganizeInspection,
        Self::Knm,
        Self::PrescriptionDeadline,
        Self::PrescriptionCheck,
    ];
    /// Строковое значение вида.
    pub fn as_str(self) -> &'static str {
        self.label()
    }
    /// Подпись вида срока.
    pub fn label(self) -> &'static str {
        match self {
            Self::CitizenReply => "ответ заявителю",
            Self::UkAnswer => "ответ УК",
            Self::OrganizeInspection => "организовать проверку",
            Self::Knm => "контрольное мероприятие",
            Self::PrescriptionDeadline => "срок предписания",
            Self::PrescriptionCheck => "проверка предписания",
            Self::Unknown => "другой срок",
        }
    }
}

impl std::fmt::Display for DeadlineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
impl std::str::FromStr for DeadlineKind {
    type Err = crate::common::UnknownValue;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str() == s)
            .ok_or_else(|| crate::common::UnknownValue {
                what: "DeadlineKind",
                value: s.to_owned(),
            })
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
    /// Начало включительного диапазона.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<NaiveDate>,
    /// Конец включительного диапазона.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<NaiveDate>,
    /// Только сроки этого специалиста.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<InspectorId>,
    /// Сколько сроков вернуть: по умолчанию 1000, не больше 5000.
    /// Если заданы обе границы и limit не указан, возвращается весь диапазон.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}
