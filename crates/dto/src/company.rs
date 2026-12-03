//! Управляющая компания: поиск (`GET /api/companies?search=`) и карточка (`GET /api/companies/{inn}`).

use serde::{Deserialize, Serialize};

use crate::common::{whole_as_int, HouseId, MonthCount};

/// Строка поиска управляющей компании.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyBrief {
    /// ИНН.
    pub inn: String,
    /// Название.
    pub name: String,
    /// Почта.
    pub email: Option<String>,
    /// Территория.
    pub territory: Option<String>,
    /// Число домов по реестру лицензий.
    pub houses_count: Option<i32>,
    /// Балл рейтинга из 100.
    pub rating_score: Option<i32>,
}

/// Параметры `GET /api/companies`: поиск по названию или началу ИНН.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompanySearchQuery {
    /// Часть названия или начало ИНН; пустая строка — все компании.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub search: String,
    /// Сколько строк вернуть: по умолчанию 20, не больше 50.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Ответ `GET /api/companies/{inn}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyDetail {
    /// ИНН.
    pub inn: String,
    /// Короткое название.
    pub name: String,
    /// Полное название.
    pub name_full: Option<String>,
    /// Вид организации: «Управляющая организация», «ТСЖ» и т. п.
    pub r#type: Option<String>,
    /// Территория.
    pub territory: Option<String>,
    /// Юридический адрес.
    pub legal_address: Option<String>,
    /// Телефон.
    pub phone: Option<String>,
    /// Почта.
    pub email: Option<String>,
    /// Сайт.
    pub site: Option<String>,
    /// Число домов по реестру лицензий на «сегодня» прототипа.
    pub houses_count: Option<i32>,
    /// Рейтинг; `null`, если компании в рейтинге нет.
    pub rating: Option<CompanyRating>,
    /// Обращения по домам компании.
    pub stats: CompanyStats,
    /// Дела об административных правонарушениях.
    pub cases: CompanyCases,
    /// Предписания по статусам, от частых к редким.
    pub prescriptions: Vec<PrescriptionStatusCount>,
    /// До десяти домов с наибольшим числом обращений за год.
    pub top_houses: Vec<CompanyTopHouse>,
    /// Обращения по месяцам за два года, включая месяцы без обращений.
    pub monthly: Vec<MonthCount>,
}

/// Место компании в рейтинге.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyRating {
    /// Балл из 100.
    pub score: i32,
    /// Место.
    pub rank: Option<i32>,
    /// Сколько компаний в рейтинге.
    pub of: i64,
    /// Откуда рейтинг.
    pub source: String,
}

/// Обращения по домам компании.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyStats {
    /// Домов с обращениями за год.
    pub houses_with_appeals: i64,
    /// Обращений за 365 дней.
    pub appeals_365d: i64,
    /// Обращений за 90 дней.
    pub appeals_90d: i64,
    /// Открыто сейчас.
    pub open_now: i64,
}

/// Дела об административных правонарушениях по компании.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyCases {
    /// Число дел.
    pub n: i64,
    /// Назначено штрафов, рублей. Целая сумма пишется в JSON без дробной части.
    #[serde(serialize_with = "whole_as_int")]
    pub fines: f64,
    /// Оплачено, рублей.
    #[serde(serialize_with = "whole_as_int")]
    pub paid: f64,
    /// Дел по поводу «не исполнено предписание».
    pub not_fulfilled: i64,
}

/// Число предписаний компании с одним статусом.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrescriptionStatusCount {
    /// Статус предписания.
    pub status: String,
    /// Сколько предписаний.
    pub n: i64,
}

/// Дом компании с числом обращений за год.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanyTopHouse {
    /// Номер дома в базе.
    pub id: HouseId,
    /// Адрес дома.
    pub address: String,
    /// Обращений за год.
    pub n: i64,
    /// Разных заявителей за год.
    pub applicants: i64,
}
