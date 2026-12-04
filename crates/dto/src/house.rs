//! Дом: сводка в карточке обращения, карточка дома, лента, поиск по адресу и «горячие» дома.

use std::ops::Deref;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{present_or_null, AppealId, HouseId, MonthCount};
use crate::queue::QueueItem;

/// Сводка по дому: приходит в карточке обращения (`house`) и целиком входит в карточку дома.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HouseSummary {
    /// Номер дома в базе.
    pub id: HouseId,
    /// Адрес дома.
    pub address: String,
    /// Территория.
    pub territory: Option<String>,
    /// Год постройки.
    pub year_built: Option<i32>,
    /// Широта; `null`, пока дому не поставлены координаты.
    pub lat: Option<f64>,
    /// Долгота.
    pub lon: Option<f64>,
    /// Адрес дома в реестре лицензий, если дом там найден.
    pub registry_address: Option<String>,
    /// Как этот же дом пишут в обращениях: дом «137-143» встречается как «д. 143», «д. 137» и т. д.
    pub aliases: Vec<String>,
    /// Управляющая компания; `null`, если не найдена.
    pub uk: Option<HouseUk>,
    /// Откуда взята УК и насколько надёжно найден дом в реестре.
    pub uk_note: Option<String>,
    /// Кто и когда управлял домом, от новых записей к старым.
    pub management_history: Vec<ManagementRecord>,
    /// Сводка по обращениям.
    pub stats: HouseStats,
    /// Действующие предписания по дому, по сроку.
    pub active_prescriptions: Vec<Prescription>,
}

/// Управляющая компания дома с контактами и рейтингом.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HouseUk {
    /// ИНН.
    pub inn: String,
    /// Название.
    pub name: String,
    /// Почта.
    pub email: Option<String>,
    /// Телефон.
    pub phone: Option<String>,
    /// Балл рейтинга из 100.
    pub rating_score: Option<i32>,
    /// Место в рейтинге.
    pub rating_rank: Option<i32>,
    /// Откуда взята связь дома с УК.
    pub source: Option<String>,
}

/// Запись реестра лицензий: кто и когда управлял домом.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManagementRecord {
    /// ИНН управляющей компании.
    pub uk_inn: Option<String>,
    /// Название управляющей компании.
    pub uk_name: Option<String>,
    /// С какого дня управляет.
    pub start_date: Option<NaiveDate>,
    /// По какой день управляла.
    pub end_date: Option<NaiveDate>,
    /// Когда дом исключён из лицензии.
    pub excluded_date: Option<NaiveDate>,
    /// Основание исключения.
    pub exclusion_basis: Option<String>,
}

/// Сводка по обращениям дома.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HouseStats {
    /// Обращений за 90 дней.
    pub appeals_90d: i64,
    /// Разных заявителей за 90 дней.
    pub applicants_90d: i64,
    /// Обращений за всё время.
    pub appeals_total: i64,
    /// Дата первого обращения.
    pub first_appeal: Option<NaiveDate>,
    /// До пяти самых частых тем за 90 дней.
    pub topics_90d: Vec<TopicCount>,
}

/// Тема и число обращений по ней.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopicCount {
    /// Тема обращения из выгрузки.
    pub topic: Option<String>,
    /// Сколько обращений.
    pub n: i64,
}

/// Предписание по дому. В прототипе предписания демонстрационные: `is_demo = true`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prescription {
    /// Номер предписания.
    pub id: String,
    /// Вид нарушения.
    pub violation_type: String,
    /// Что требуется сделать.
    pub requirement: String,
    /// Когда выдано.
    pub issued_date: NaiveDate,
    /// Срок исполнения.
    pub deadline_date: NaiveDate,
    /// Дата проверки исполнения.
    pub check_date: Option<NaiveDate>,
    /// Статус: «действует», «срок истёк, проверка не проведена» и т. д.
    pub status: String,
    /// Демонстрационные данные.
    pub is_demo: bool,
    /// Обращение, из которого выдано предписание; у демонстрационных — `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
}

wire_enum! {
    label;
    /// Вид записи в ленте дома.
    pub enum TimelineKind {
        /// Обращение по дому.
        Appeal = "обращение",
        /// Действие инспектора по обращению этого дома.
        Action = "действие",
        /// Дело об административном правонарушении.
        Case = "дело",
        /// Предписание.
        Prescription = "предписание",
    }
}

/// Запись ленты дома. Набор полей зависит от вида записи.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineItem {
    /// Дата записи.
    pub date: Option<NaiveDate>,
    /// Вид записи.
    pub kind: TimelineKind,
    /// Номер обращения: у обращений и действий.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appeal_id: Option<AppealId>,
    /// Заголовок: тема обращения, название действия, статья дела, номер и вид предписания.
    pub title: Option<String>,
    /// Короткий текст записи.
    pub text: String,
    /// Открыто ли обращение: только у обращений.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
    /// Ответ заявителю. У обращений ключ есть всегда (`Some(None)` — ответа ещё нет, в JSON `null`),
    /// у остальных записей его нет (`None`). Текст удобнее брать через [`TimelineItem::answer_text`].
    #[serde(default, skip_serializing_if = "Option::is_none", with = "present_or_null")]
    pub answer: Option<Option<String>>,
    /// Демонстрационные данные: только у предписаний.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo: Option<bool>,
}

impl TimelineItem {
    /// Текст ответа заявителю, если запись — обращение с ответом.
    pub fn answer_text(&self) -> Option<&str> {
        self.answer.as_ref()?.as_deref()
    }
}

/// Ответ `GET /api/houses/{id}`: сводка по дому и то, что есть только в карточке дома.
///
/// В JSON поля сводки лежат на том же уровне, что и остальные.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HouseDetail {
    /// Сводка по дому: те же поля, что в карточке обращения.
    #[serde(flatten)]
    pub summary: HouseSummary,
    /// Обращения по месяцам за два года, включая месяцы без обращений.
    pub monthly: Vec<MonthCount>,
    /// Открытые обращения по дому, от большего балла к меньшему.
    pub open_appeals: Vec<QueueItem>,
    /// Лента дома: последние 60 записей от новых к старым.
    pub timeline: Vec<TimelineItem>,
    /// Сколько записей в ленте всего.
    pub timeline_total: i64,
}

impl Deref for HouseDetail {
    type Target = HouseSummary;

    fn deref(&self) -> &HouseSummary {
        &self.summary
    }
}

/// Строка поиска дома по адресу (`GET /api/houses?search=`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HouseSearchItem {
    /// Номер дома в базе.
    pub id: HouseId,
    /// Адрес дома.
    pub address: String,
    /// Территория.
    pub territory: Option<String>,
    /// Код муниципалитета.
    pub municipality: String,
    /// Название управляющей компании.
    pub uk_name: Option<String>,
}

/// Параметры `GET /api/houses`: поиск по адресу, в том числе по тому, как дом пишут в обращениях.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HouseSearchQuery {
    /// Слова адреса; пустая строка — пустой ответ.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub search: String,
    /// Сколько строк вернуть: по умолчанию 15, не больше 50.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Дом, где за 90 дней писали разные жильцы: строка `hot_houses` в обзоре дня. Вторая версия.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotHouse {
    /// Номер дома в базе.
    pub house_id: HouseId,
    /// Адрес дома.
    pub address: String,
    /// Название управляющей компании.
    pub uk_name: Option<String>,
    /// Обращений за 90 дней.
    pub appeals_90d: i64,
    /// Разных заявителей за 90 дней.
    pub applicants_90d: i64,
    /// Сколько обращений по дому открыто сейчас.
    pub open: i64,
}

/// Строка ответа `GET /api/houses/hot`: то же, что [`HotHouse`], и ещё три поля. Вторая версия.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotHouseRow {
    /// Номер дома в базе.
    pub house_id: HouseId,
    /// Адрес дома.
    pub address: String,
    /// Территория.
    pub territory: Option<String>,
    /// ИНН управляющей компании.
    pub uk_inn: Option<String>,
    /// Название управляющей компании.
    pub uk_name: Option<String>,
    /// Обращений за 90 дней.
    pub appeals_90d: i64,
    /// Разных заявителей за 90 дней.
    pub applicants_90d: i64,
    /// Сколько обращений по дому открыто сейчас.
    pub open: i64,
    /// Дата последнего обращения.
    pub last_received: NaiveDate,
}

/// Параметры `GET /api/houses/hot`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotHousesQuery {
    /// Сколько домов вернуть: от 1 до 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}
