//! `GET /api/visits`: выезды на день и порядок объезда.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, HouseId, InspectorId, LatLon};

wire_enum! {
    label;
    /// Вид выезда.
    pub enum VisitKind {
        /// Проверка исполнения предписания.
        PrescriptionCheck = "проверка предписания",
        /// Контрольное мероприятие по обращению.
        Knm = "контрольное мероприятие",
    }
}

/// Точка выезда. У проверки предписания есть `prescription_id` и `demo`, у контрольного мероприятия — `appeal_id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisitPoint {
    /// Вид выезда.
    pub kind: VisitKind,
    /// Вид нарушения у предписания или тема обращения.
    pub title: Option<String>,
    /// Номер предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescription_id: Option<String>,
    /// Номер обращения.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
    /// Номер дома в базе; отсутствует, если обращение не привязано к дому.
    pub house_id: Option<HouseId>,
    /// Адрес дома.
    pub address: Option<String>,
    /// Широта; `null`, если у дома нет координат.
    pub lat: Option<f64>,
    /// Долгота.
    pub lon: Option<f64>,
    /// Демонстрационные данные: только у предписаний.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo: Option<bool>,
    /// Номер специалиста, чей это выезд.
    pub inspector: Option<InspectorId>,
    /// Очередь выезда: 1 — срочно (авария или угроза жизни), 2 — раньше остальных, 3 — обычный порядок.
    #[serde(default = "ordinary")]
    pub priority: u8,
    /// Почему выезд стоит в своей очереди; у обычных выездов нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority_reason: Option<String>,
}

/// Ответ `GET /api/visits`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisitsResponse {
    /// День выездов.
    pub day: NaiveDate,
    /// Точки стоят в оптимальном порядке объезда; иначе отсортированы по адресу.
    pub ordered: bool,
    /// Длина круга по прямой от старта и обратно, км; `null`, если порядок не посчитан.
    pub km_straight: Option<f64>,
    /// Точки; дома без координат стоят в конце и в маршрут не входят.
    pub points: Vec<VisitPoint>,
    /// Точка старта, от которой считался порядок. У прежнего сервера `null`, если её не передали и нет в настройках;
    /// во второй версии есть всегда.
    pub start: Option<LatLon>,
    /// Точка старта не передана и не задана в настройках: сервер взял центр Калининграда. Вторая версия.
    pub start_default: bool,
    /// Возвращаться ли в конце в точку старта (учтено в порядке и в `km_straight`).
    #[serde(default = "yes")]
    pub round_trip: bool,
    /// Пояснение: сколько домов без координат или почему порядок не посчитан.
    pub note: Option<String>,
}

/// Параметры `GET /api/visits`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VisitsQuery {
    /// День; без него — «сегодня» прототипа.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<NaiveDate>,
    /// Только выезды этого специалиста.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector: Option<InspectorId>,
    /// Широта точки старта.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_lat: Option<f64>,
    /// Долгота точки старта.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_lon: Option<f64>,
    /// Вернуться ли в точку старта; по умолчанию да.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_trip: Option<bool>,
}

fn ordinary() -> u8 {
    3
}

fn yes() -> bool {
    true
}

/// `GET /api/geocode?q=`: место, откуда инспектор выезжает, по адресу.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// Адрес так, как его нашёл геокодер.
    pub label: String,
    /// Широта.
    pub lat: f64,
    /// Долгота.
    pub lon: f64,
}

/// Параметры `GET /api/geocode`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GeocodeQuery {
    /// Адрес, как его набрал инспектор.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub q: String,
}
