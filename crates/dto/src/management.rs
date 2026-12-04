//! Кабинет администратора: сводки отдела, округа, инспекторы, карта обращений и журнал.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, HouseId, InspectorId, Severity};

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
    pub id: InspectorId,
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
    /// Кто закреплён за округом, по номерам.
    pub assigned: Vec<InspectorId>,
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

/// Ответ `GET /api/management/summary`: сводные индикаторы отдела.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentSummary {
    /// «Сегодня» прототипа: от него считаются недели.
    pub today: NaiveDate,
    /// Последний день недели: «сегодня» плюс 7 дней.
    pub week_end: NaiveDate,
    /// Обращений в работе (открытых).
    pub in_work: i64,
    /// Из них ждут ответа УК: запрос отправлен, срок ответа УК ещё идёт или уже вышел.
    pub waiting_uk: i64,
    /// Открытых обращений, по которым заявителю не ответили в срок.
    pub citizen_overdue: i64,
    /// Контрольных мероприятий на ближайшие 7 дней, включая сегодня.
    pub knm_week: i64,
    /// Действующих предписаний со сроком исполнения в ближайшие 7 дней, включая сегодня.
    pub prescriptions_week: i64,
}

/// Открытое обращение на карте всех обращений.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepartmentPoint {
    /// Обращение.
    pub appeal_id: AppealId,
    /// Тяжесть: 0–3.
    pub severity: u8,
    /// Широта дома.
    pub lat: f64,
    /// Долгота дома.
    pub lon: f64,
    /// Тип проблемы: «Нет отопления».
    pub label: String,
    /// Адрес из обращения.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    pub days_left: i32,
    /// Кто ведёт обращение.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector: Option<InspectorId>,
}

/// Ответ `GET /api/management/map`: все открытые обращения, у дома которых есть координаты.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepartmentMap {
    /// Точки на карте.
    pub points: Vec<DepartmentPoint>,
    /// Открытых обращений без координат: на карте их нет.
    pub without_coordinates: i64,
}

/// Открытое обращение инспектора в раскрытой строке таблицы.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorAppeal {
    /// Обращение.
    pub id: AppealId,
    /// Тип проблемы.
    pub problem: String,
    /// Адрес.
    pub address: Option<String>,
    /// Тяжесть.
    pub severity: Severity,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    pub days_left: i32,
}

/// Предписание инспектора.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorPrescription {
    /// Номер записи.
    pub id: String,
    /// Номер предписания.
    pub number: Option<String>,
    /// Дом: по нему открывается карточка дома.
    pub house_id: Option<HouseId>,
    /// Адрес дома.
    pub address: Option<String>,
    /// Вид нарушения: «Отопление».
    pub violation: Option<String>,
    /// Срок исполнения.
    pub deadline: Option<NaiveDate>,
    /// Дата проверки исполнения.
    pub check_date: Option<NaiveDate>,
    /// Состояние: «действует», «срок истёк, проверка не проведена».
    pub status: Option<String>,
    /// Предписание выдумано для показа: настоящих данных о предписаниях у нас нет.
    pub demo: bool,
    /// Обращение, из которого выдано предписание.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
    /// Когда выдано.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued: Option<NaiveDate>,
}

/// Итог контрольного мероприятия, отмеченный инспектором.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorKnmResult {
    /// Обращение, по которому проведено.
    pub appeal_id: AppealId,
    /// День проведения.
    pub date: NaiveDate,
    /// Нарушение выявлено.
    pub violation: bool,
    /// Адрес.
    pub address: Option<String>,
    /// Тип проблемы.
    pub problem: String,
}

/// Плановое контрольное мероприятие инспектора.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorKnm {
    /// Обращение, по которому назначено.
    pub appeal_id: AppealId,
    /// Дата мероприятия.
    pub date: NaiveDate,
    /// Адрес.
    pub address: Option<String>,
    /// Тип проблемы.
    pub problem: String,
}

/// Ответ `GET /api/management/inspectors/{id}`: что у инспектора на руках.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorDetail {
    /// Открытые обращения по приоритету, первые из них.
    pub appeals: Vec<InspectorAppeal>,
    /// Сколько всего открытых обращений.
    pub appeals_total: i64,
    /// Действующие предписания по сроку.
    pub prescriptions: Vec<InspectorPrescription>,
    /// Плановые контрольные мероприятия по дате, начиная с сегодняшней.
    pub knm: Vec<InspectorKnm>,
    /// Предписания, выданные за последние 7 дней, от новых к старым.
    #[serde(default)]
    pub issued_week: Vec<InspectorPrescription>,
    /// Итоги контрольных мероприятий за последние 7 дней, от новых к старым.
    #[serde(default)]
    pub knm_results_week: Vec<InspectorKnmResult>,
}
