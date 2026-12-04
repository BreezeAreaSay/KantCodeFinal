//! «Входящие» администратора: `GET /api/inbox` и действия `POST /api/inbox/{id}/…`.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, InspectorId, Severity, UkRef};

wire_enum! {
    /// Этап обращения: у кого оно сейчас.
    pub enum AppealStage {
        /// У администратора: запросы в УК и администрацию, ожидание ответов. Инспектору срок проверки не показывается.
        Admin = "admin",
        /// Передано инспектору: лежит в его очереди и в «Моём дне».
        Inspector = "inspector",
    }
}

wire_enum! {
    /// Колонка «Входящих».
    pub enum InboxPhase {
        /// Поступило: запросов ещё нет.
        New = "new",
        /// Ждём ответа УК и администрации; срок — в рабочих днях.
        Waiting = "waiting",
        /// Ответ получен: администратор решает.
        Answered = "answered",
        /// Срок ответа вышел.
        Overdue = "overdue",
    }
}

wire_enum! {
    /// Кому адресован запрос и от кого пришёл ответ.
    pub enum InboxParty {
        /// Управляющая компания дома.
        Uk = "uk",
        /// Администрация муниципалитета.
        Omsu = "omsu",
    }
}

wire_enum! {
    /// Доказательства в ответе.
    pub enum EvidenceKind {
        /// Фото.
        Photo = "photo",
        /// Акт.
        Act = "act",
        /// Доказательств нет.
        None = "none",
    }
}

/// Отправленный запрос.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxRequest {
    /// Когда отмечен отправленным.
    pub sent: NaiveDate,
    /// До какого дня ждём ответ.
    pub due: NaiveDate,
}

/// Полученный ответ.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxAnswer {
    /// Когда отмечен полученным.
    pub date: NaiveDate,
    /// От кого.
    pub from: InboxParty,
    /// Есть ли доказательства.
    pub evidence: EvidenceKind,
    /// Заметка администратора.
    pub note: String,
}

/// Обращение во «Входящих».
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxItem {
    /// Номер обращения.
    pub id: AppealId,
    /// Колонка.
    pub phase: InboxPhase,
    /// Когда поступило.
    pub received: NaiveDate,
    /// Срок ответа заявителю.
    pub reply_due: NaiveDate,
    /// Дней до срока ответа заявителю; отрицательное — просрочен.
    pub days_left: i32,
    /// Тяжесть проблемы.
    pub severity: Severity,
    /// Тип проблемы.
    pub problem: String,
    /// Начало текста обращения.
    pub text: String,
    /// Адрес.
    pub address: Option<String>,
    /// Код округа (пять знаков ОКТМО); `None` — округ не определился.
    pub district: Option<String>,
    /// Название округа.
    pub district_name: Option<String>,
    /// Управляющая компания дома.
    pub uk: Option<UkRef>,
    /// Запрос в УК.
    pub uk_request: Option<InboxRequest>,
    /// Запрос в администрацию.
    pub omsu_request: Option<InboxRequest>,
    /// До какого дня ждём ответ (последний из сроков).
    pub wait_due: Option<NaiveDate>,
    /// Рабочих дней до срока ответа на запрос; отрицательное — просрочен.
    pub wait_days: Option<i64>,
    /// Полученный ответ.
    pub answer: Option<InboxAnswer>,
}

/// Округ в списке фильтра.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxDistrict {
    /// Код округа.
    pub code: String,
    /// Название.
    pub name: String,
    /// Сколько обращений у администратора в этом округе.
    pub count: i64,
}

/// Сколько обращений в каждой колонке (с учётом фильтра по округу).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxCounts {
    /// Новые.
    pub new: i64,
    /// Ждём ответа.
    pub waiting: i64,
    /// Ответ получен.
    pub answered: i64,
    /// Просрочен ответ.
    pub overdue: i64,
}

/// Ответ `GET /api/inbox`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxResponse {
    /// «Сегодня» прототипа.
    pub today: NaiveDate,
    /// Округа с числом обращений; пустые тоже есть.
    pub districts: Vec<InboxDistrict>,
    /// Итоги по колонкам.
    pub counts: InboxCounts,
    /// Обращения: по `limit` на колонку, внутри колонки по сроку ответа заявителю.
    pub items: Vec<InboxItem>,
}

/// Тело `POST /api/inbox/{id}/sent`: запрос отмечен отправленным.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxSentBody {
    /// Кому.
    pub to: InboxParty,
    /// Почта, на которую отправлено.
    #[serde(default)]
    pub to_email: String,
    /// Название получателя.
    #[serde(default)]
    pub to_name: String,
    /// Текст письма.
    #[serde(default)]
    pub body: String,
}

/// Тело `POST /api/inbox/{id}/answer`: ответ получен.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxAnswerBody {
    /// От кого.
    pub from: InboxParty,
    /// Доказательства.
    pub evidence: EvidenceKind,
    /// Заметка.
    #[serde(default)]
    pub note: String,
}

/// Тело `POST /api/inbox/{id}/close`: нарушение устранено — ответ заявителю и закрытие.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxCloseBody {
    /// Текст ответа заявителю.
    pub body: String,
}

/// Тело `POST /api/inbox/{id}/handover`: передать инспектору.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InboxHandoverBody {
    /// Кому; без номера — наименее загруженному из закреплённых за округом.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector: Option<InspectorId>,
    /// Заметка.
    #[serde(default)]
    pub note: String,
}

/// Инспектор из числа тех, кому можно передать.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoverCandidate {
    /// Номер.
    pub id: InspectorId,
    /// Имя.
    pub name: String,
    /// Переданных ему открытых обращений сейчас.
    pub open: i64,
}

/// Ответ `GET /api/inbox/{id}/handover`: кому можно передать.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoverOptions {
    /// Название округа; `None`, если округ не определился.
    pub district_name: Option<String>,
    /// Закреплённые за округом, по возрастанию нагрузки; без закрепления — все инспекторы.
    pub inspectors: Vec<HandoverCandidate>,
    /// Предложение по умолчанию: наименее загруженный.
    pub default: Option<InspectorId>,
    /// Закреплённых за округом нет, показаны все.
    pub fallback: bool,
}

/// Ответ `GET /api/inbox/{id}/citizen-draft`: шаблон ответа заявителю при «устранено».
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxCitizenDraft {
    /// Текст ответа.
    pub body: String,
}

/// Адресаты письма и их почта из справочника округа: `GET /api/inbox/{id}/recipients`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxRecipients {
    /// Управляющая компания дома; `None` — не найдена.
    pub uk_name: Option<String>,
    /// Почта УК из справочника; пусто — вписывает администратор.
    pub uk_email: String,
    /// Администрация округа обращения; `None` — округ не определился.
    pub omsu_name: Option<String>,
    /// Почта администрации из справочника; пусто — вписывает администратор.
    pub omsu_email: String,
}
