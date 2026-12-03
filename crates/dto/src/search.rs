//! `GET /api/search`: общий поиск по обращениям, домам и компаниям. Вторая версия.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::AppealId;
use crate::company::CompanyBrief;
use crate::house::HouseSearchItem;

/// Ответ `GET /api/search?q=`: в каждом списке не больше шести строк.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResponse {
    /// Обращения: по номеру, если запрос из цифр, иначе открытые по словам адреса.
    pub appeals: Vec<SearchAppeal>,
    /// Дома: как `GET /api/houses?search=`.
    pub houses: Vec<HouseSearchItem>,
    /// Компании: как `GET /api/companies?search=`.
    pub companies: Vec<CompanyBrief>,
}

/// Обращение в результатах поиска.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchAppeal {
    /// Номер обращения.
    pub id: AppealId,
    /// Адрес из обращения.
    pub address: Option<String>,
    /// Название типа проблемы.
    pub problem_label: String,
    /// Открыто ли обращение.
    pub is_open: bool,
    /// Дата поступления.
    pub received: NaiveDate,
}

/// Параметры `GET /api/search`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchQuery {
    /// Запрос; пустой или короче двух символов — три пустых списка.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub q: String,
}
