//! `GET /api/meta`: «сегодня» прототипа, счётчики и справочники.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{Counts, InspectorId, Severity};
use crate::draft::CitizenAnswerKind;
use crate::events::EventType;

/// Ответ `GET /api/meta`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// «Сегодня» прототипа: берётся из базы, а не из часов компьютера.
    pub today: NaiveDate,
    /// Счётчики по всем специалистам.
    pub counts: Counts,
    /// Специалисты по порядку номеров.
    pub inspectors: Vec<Inspector>,
    /// Подписи к тяжести; в JSON ключи — строки `"0"`…`"3"`.
    pub severity_labels: BTreeMap<Severity, String>,
    /// Типы проблем из `config/problem_types.json`.
    pub problem_types: Vec<ProblemType>,
    /// Названия действий инспектора.
    pub event_types: BTreeMap<EventType, String>,
    /// Названия видов ответа заявителю.
    pub citizen_answer_kinds: BTreeMap<CitizenAnswerKind, String>,
    /// Настройки карты.
    pub map: MapSettings,
}

/// Специалист.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inspector {
    /// Номер.
    pub id: InspectorId,
    /// Имя для показа.
    pub name: String,
}

/// Тип проблемы в справочнике.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProblemType {
    /// Код.
    pub code: String,
    /// Название.
    pub label: String,
    /// Тяжесть вне сезона.
    pub severity: Severity,
    /// Нормативный срок устранения в днях; `null`, если норматива нет.
    pub norm_days: Option<i32>,
    /// Срок сверен с документом.
    pub norm_verified: bool,
}

/// Настройки карты из окружения сервера.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapSettings {
    /// Ключ Яндекс Карт для интерфейса; `null`, если не задан.
    pub yandex_key: Option<String>,
    /// Точка старта выездов из настроек.
    pub start: MapStart,
}

/// Точка старта из настроек: обе координаты `null`, если она не задана.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapStart {
    /// Широта.
    pub lat: Option<f64>,
    /// Долгота.
    pub lon: Option<f64>,
}
