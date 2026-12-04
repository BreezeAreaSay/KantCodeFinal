//! `GET /api/queue`: очередь открытых обращений по приоритету.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{is_false, AppealId, ChainStatus, CitizenStatus, Counts, HouseId, InspectorId, ProblemRef, Reason, Severity, UkRef, UkStatus};

/// Строка очереди. Такие же строки приходят в карточке дома (`open_appeals`), в обзоре дня (`take_now`)
/// и в ответе на загрузку файла (`top`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueItem {
    /// Номер обращения.
    pub id: AppealId,
    /// Дата поступления.
    pub received: NaiveDate,
    /// Канал: ПОС, ГИС ЖКХ, ЦУР, почта, ввод вручную.
    pub source: String,
    /// Адрес, как он написан в обращении.
    pub address: Option<String>,
    /// Дом из реестра, если обращение к нему привязалось.
    pub house_id: Option<HouseId>,
    /// Территория дома.
    pub territory: Option<String>,
    /// Тема обращения из выгрузки.
    pub topic: Option<String>,
    /// Начало текста обращения, не длиннее 180 знаков.
    pub text: String,
    /// Тип проблемы.
    pub problem: ProblemRef,
    /// Балл приоритета: всегда сумма `points` в `reasons`.
    pub score: i32,
    /// Тяжесть с учётом сезона.
    pub severity: Severity,
    /// Подпись к тяжести.
    pub severity_label: String,
    /// Дней до срока ответа заявителю; отрицательное — срок вышел.
    pub days_left: i32,
    /// Срок ответа заявителю.
    pub reply_due: NaiveDate,
    /// Срок инспектора: к этой дате нужно организовать контрольное мероприятие. Всегда не позже `reply_due` минус 5 дней.
    /// Когда мероприятие назначено (`knm_date` не `null`), срок выполнен: показывать его не нужно.
    pub inspect_due: NaiveDate,
    /// Дней до срока инспектора; отрицательное — срок вышел.
    pub inspect_days_left: i32,
    /// Причины приоритета от большего веса к меньшему.
    pub reasons: Vec<Reason>,
    /// Статус дорожки УК.
    pub uk_status: UkStatus,
    /// Статус дорожки заявителя.
    pub citizen_status: CitizenStatus,
    /// До какого дня ждём ответ УК.
    pub uk_due: Option<NaiveDate>,
    /// Дата назначенного контрольного мероприятия; после отмеченного итога — `null`.
    pub knm_date: Option<NaiveDate>,
    /// Цепочка «КНМ → предписание → проверка»: где обращение сейчас.
    #[serde(default)]
    pub chain: ChainStatus,
    /// Номер действующего предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescription_number: Option<String>,
    /// Срок исполнения действующего предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescription_deadline: Option<NaiveDate>,
    /// День проверки исполнения действующего предписания.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prescription_check: Option<NaiveDate>,
    /// Кто ведёт.
    pub assignee: Option<InspectorId>,
    /// Управляющая компания дома; `null`, если дома нет или УК не найдена.
    pub uk: Option<UkRef>,
    /// Единственная строка, которую очередь показывает под адресом. Вторая версия.
    pub brief: Brief,
}

/// Строка «почему» под адресом в очереди.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    /// Что это за строка.
    pub kind: BriefKind,
    /// Готовый текст; даты в нём — `ДД.ММ` без года.
    pub text: String,
}

wire_enum! {
    /// Вид строки `brief`.
    pub enum BriefKind {
        /// Что уже сделано: проверка назначена, запрос отправлен, УК ответила.
        State = "state",
        /// На что обратить внимание: нет дома, нет УК, по дому уже есть запрос.
        Flag = "flag",
        /// Причина приоритета из `reasons`.
        Reason = "reason",
    }
}

/// Категория обращений и сколько открытых обращений в ней у того же специалиста.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CategoryCount {
    /// Код из раздела `categories` в `config/problem_types.json`.
    pub code: String,
    /// Название для показа.
    pub label: String,
    /// Открытых обращений в категории.
    pub count: i64,
}

/// Ответ `GET /api/queue`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueResponse {
    /// Сколько обращений подходит под фильтры; за один запрос приходит не больше 200 строк.
    pub total: i64,
    /// Счётчики по тому же специалисту, что и список; фильтры тяжести и статуса на них не влияют.
    pub counts: Counts,
    /// Все категории в порядке показа, с числом обращений; фильтры, кроме специалиста, на них не влияют.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<CategoryCount>,
    /// Строки от большего балла к меньшему.
    pub items: Vec<QueueItem>,
}

/// Параметры `GET /api/queue`. Пустые поля в запрос не попадают.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueueFilters {
    /// Только обращения этого специалиста.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<InspectorId>,
    /// Только эта территория.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub territory: Option<String>,
    /// Только эта тяжесть.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// Только этот статус УК.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uk_status: Option<UkStatus>,
    /// Только этот статус заявителя.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citizen_status: Option<CitizenStatus>,
    /// Только эта категория: код из `categories` ответа.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Тяжесть 2 и 3. Вторая версия.
    #[serde(default, skip_serializing_if = "is_false")]
    pub urgent: bool,
    /// До срока ответа 5 дней и меньше, включая просроченные, но без срочных (тяжесть 2 и 3): они в `urgent`. Вторая версия.
    #[serde(default, skip_serializing_if = "is_false")]
    pub soon: bool,
    /// Статус УК «ждём ответ» или «ответа нет, срок вышел». Вторая версия.
    #[serde(default, skip_serializing_if = "is_false")]
    pub uk_waiting: bool,
    /// Сколько строк вернуть: по умолчанию 50, не больше 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Сколько строк пропустить.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
}
