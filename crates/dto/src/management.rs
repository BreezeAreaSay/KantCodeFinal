//! Сводки руководителя и журнал обращений отдела.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Сводка по одной территории, компании или сотруднику.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentRow {
    /// Муниципалитет, УК или сотрудник.
    pub name: String,
    /// ИНН для ссылки на карточку УК.
    pub company_inn: Option<String>,
    /// Всего обращений.
    pub total: i64,
    /// Обращения в работе.
    pub open: i64,
    /// Закрытые обращения.
    pub closed: i64,
}

/// Статистика отдела.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentStats {
    /// По территориям.
    pub districts: Vec<DepartmentRow>,
    /// По управляющим компаниям.
    pub companies: Vec<DepartmentRow>,
    /// По исполнителям.
    pub inspectors: Vec<DepartmentRow>,
}

/// Строка журнала обращений.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentAppeal {
    /// Номер обращения.
    pub id: i64,
    /// Дата поступления.
    pub received: NaiveDate,
    /// Тема обращения.
    pub problem: String,
    /// Адрес.
    pub address: Option<String>,
    /// Исполнитель.
    pub inspector: Option<String>,
    /// Обращение ещё в работе.
    pub open: bool,
}

/// Одна страница журнала.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentAppeals {
    /// Строки в порядке поступления.
    pub items: Vec<DepartmentAppeal>,
    /// Есть ещё записи.
    pub more: bool,
}

/// Сколько открытых обращений округа ведёт один инспектор.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistrictInspector {
    /// Инспектор.
    pub id: crate::InspectorId,
    /// Открытых обращений в округе.
    pub open: i64,
}

/// Обращения одного муниципального или городского округа.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistrictStat {
    /// Первые пять знаков ОКТМО: по ним интерфейс находит контур округа.
    pub code: String,
    /// Короткое название: «Зеленоградский», «Калининград».
    pub name: String,
    /// Полное название: «Зеленоградский муниципальный округ».
    pub full_name: String,
    /// Население на 1 января 2025 года (Росстат).
    pub population: i64,
    /// Поступило за 365 дней до «сегодня».
    pub year: i64,
    /// Открытых сейчас.
    pub open: i64,
    /// Открытых срочных: аварийные и опасные.
    pub urgent: i64,
    /// Всего в базе; 0 — обращений из округа в выгрузке нет.
    pub total: i64,
    /// Кто ведёт открытые обращения округа, по убыванию.
    pub inspectors: Vec<DistrictInspector>,
}

/// Ответ `GET /api/management/districts`: карта обращений по округам области.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistrictsResponse {
    /// «Сегодня» прототипа: от него считаются 12 месяцев.
    pub today: NaiveDate,
    /// Все 22 округа области.
    pub districts: Vec<DistrictStat>,
    /// Обращения за 12 месяцев, округ которых не определился по адресу и ОКТМО.
    pub unknown_year: i64,
}
