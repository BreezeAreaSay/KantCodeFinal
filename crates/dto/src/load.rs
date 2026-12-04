//! Нагрузка по специалистам (`GET /api/load`) и перераспределение (`/api/load/suggest`, `/api/load/apply`).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, InspectorId, Severity};

/// Нагрузка одного специалиста.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InspectorLoad {
    /// Номер специалиста.
    pub id: InspectorId,
    /// Имя.
    pub name: String,
    /// Открытых обращений.
    pub open: i64,
    /// Из них с тяжестью 2 и 3.
    pub urgent: i64,
    /// Из них до срока ответа 5 дней и меньше, включая просроченные.
    pub reply_soon: i64,
    /// Сколько его открытых обращений с назначенной проверкой: их не передают. Вторая версия.
    pub knm: i64,
    /// Выездов на ближайшие 7 дней: проверки предписаний и контрольные мероприятия.
    pub visits_7d: i64,
    /// Перегружен: открытых больше полутора средних и не меньше десяти.
    pub overloaded: bool,
    /// За какими округами закреплён: короткие названия («Калининград», «Гурьевский») по цепочке соседей.
    pub districts: Vec<String>,
    /// Действующих предписаний.
    pub prescriptions: i64,
    /// Контрольных мероприятий на ближайшие 7 дней, включая сегодня.
    pub knm_7d: i64,
    /// Предписаний, выданных за последние 7 дней.
    #[serde(default)]
    pub issued_7d: i64,
    /// Контрольных мероприятий с отмеченным итогом за последние 7 дней.
    #[serde(default)]
    pub knm_done_7d: i64,
    /// Из них с нарушением.
    #[serde(default)]
    pub knm_violations_7d: i64,
}

/// Ответ `GET /api/load`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadResponse {
    /// «Сегодня» прототипа.
    pub today: NaiveDate,
    /// Среднее число открытых обращений на специалиста, до десятых.
    pub average_open: f64,
    /// Специалисты по порядку номеров.
    pub inspectors: Vec<InspectorLoad>,
}

/// Ответ `GET /api/load/suggest`: предложение, что передать. Запрос ничего не меняет. Вторая версия.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadSuggestion {
    /// Среднее число открытых обращений на специалиста.
    pub average_open: f64,
    /// Порог перегрузки: `ceil(1.15 × среднее)`.
    pub limit: i64,
    /// Сколько обращений предлагается передать.
    pub total: i64,
    /// Перегруженные специалисты, у которых забирают, от самого загруженного.
    pub from: Vec<InspectorId>,
    /// Наименьшее и наибольшее число открытых после передачи.
    pub after: LoadAfter,
    /// Что кому передать.
    pub moves: Vec<SuggestedMove>,
}

/// Наименьшее и наибольшее число открытых обращений у специалистов после передачи.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadAfter {
    /// Наименьшее.
    pub min: i64,
    /// Наибольшее.
    pub max: i64,
}

/// Одна предложенная передача обращения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SuggestedMove {
    /// Номер обращения.
    pub appeal_id: AppealId,
    /// У кого забрать.
    pub from: InspectorId,
    /// Кому передать.
    pub to: InspectorId,
    /// Адрес из обращения.
    pub address: Option<String>,
    /// Название типа проблемы.
    pub problem_label: String,
    /// Тяжесть.
    pub severity: Severity,
    /// Дней до срока ответа заявителю.
    pub days_left: i32,
}

/// Тело `POST /api/load/apply`: передать обращения одной операцией. Вторая версия.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LoadApplyBody {
    /// Что кому передать.
    pub moves: Vec<LoadMove>,
    /// Кто передаёт.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<InspectorId>,
}

/// Передача одного обращения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadMove {
    /// Номер обращения.
    pub appeal_id: AppealId,
    /// Кому передать.
    pub to: InspectorId,
}

/// Ответ `POST /api/load/apply`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadApplyResponse {
    /// Сколько обращений передано.
    pub moved: i64,
}
