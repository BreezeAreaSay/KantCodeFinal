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
