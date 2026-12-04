//! Черновик письма: `POST /api/appeals/{id}/draft`. Черновик ничего не сохраняет.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

wire_enum! {
    /// Вид письма, которое просят собрать.
    pub enum DraftKind {
        /// Запрос в управляющую компанию.
        UkRequest = "uk_request",
        /// Информационное письмо в управляющую компанию.
        InfoLetter = "info_letter",
        /// Ответ заявителю; какой именно — в `citizen_kind`.
        CitizenAnswer = "citizen_answer",
    }
}

impl Default for DraftKind {
    /// Как у сервера: без `kind` собирается запрос в УК.
    fn default() -> Self {
        DraftKind::UkRequest
    }
}

wire_enum! {
    /// Вид ответа заявителю. Названия для показа сервер отдаёт в `citizen_answer_kinds` ответа `/api/meta`.
    pub enum CitizenAnswerKind {
        /// В управляющую компанию направлено письмо.
        UkLetterSent = "uk_letter_sent",
        /// Назначено контрольное мероприятие.
        KnmPlanned = "knm_planned",
        /// По дому действует предписание.
        PrescriptionActive = "prescription_active",
        /// Контрольное мероприятие проведено, нарушений не выявлено.
        KnmNoViolation = "knm_no_violation",
        /// Выявлено нарушение, выдано предписание со сроком.
        PrescriptionIssued = "prescription_issued",
        /// Предписание исполнено, нарушение устранено.
        PrescriptionDone = "prescription_done",
        /// Предписание не исполнено, выдано новое со сроком.
        PrescriptionNotDone = "prescription_not_done",
    }
}

/// Тело `POST /api/appeals/{id}/draft`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DraftBody {
    /// Вид письма.
    #[serde(default)]
    pub kind: DraftKind,
    /// Вид ответа заявителю: нужен при `kind = citizen_answer`; без него сервер берёт `uk_letter_sent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citizen_kind: Option<CitizenAnswerKind>,
    /// ИНН управляющей компании, если она выбрана вручную.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uk_inn: Option<String>,
}

/// Ответ `POST /api/appeals/{id}/draft`: письмо в УК или ответ заявителю.
///
/// В JSON это один объект; виды различаются набором полей и значением `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Draft {
    /// Запрос или информационное письмо в управляющую компанию.
    Letter(LetterDraft),
    /// Ответ заявителю.
    CitizenAnswer(CitizenAnswerDraft),
}

impl Draft {
    /// Текст письма.
    pub fn body(&self) -> &str {
        match self {
            Draft::Letter(letter) => &letter.body,
            Draft::CitizenAnswer(answer) => &answer.body,
        }
    }
}

/// Черновик письма в управляющую компанию.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LetterDraft {
    /// `uk_request` или `info_letter`.
    pub kind: DraftKind,
    /// Название получателя; пустая строка, если УК неизвестна.
    pub to_name: String,
    /// Почта получателя; пустая строка, если её нет.
    pub to_email: String,
    /// Тема письма.
    pub subject: String,
    /// Текст письма.
    pub body: String,
    /// Срок ответа УК; у информационного письма его нет.
    pub due_date: Option<NaiveDate>,
    /// В письмо попал номер квартиры.
    pub apartment_included: bool,
    /// Что проверка нашла в тексте лишнего (телефон, ФИО и т. п.); пустой список — письмо чистое.
    pub check: Vec<String>,
    /// ИНН получателя; `null`, если УК неизвестна. Вторая версия.
    pub to_inn: Option<String>,
}

/// Черновик ответа заявителю: вид, заголовок и текст.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CitizenAnswerDraft {
    /// Вид ответа.
    pub kind: CitizenAnswerKind,
    /// Название вида ответа.
    pub title: String,
    /// Текст ответа.
    pub body: String,
    /// Всегда `null`: получатель — заявитель, ИНН у него нет. Вторая версия.
    pub to_inn: Option<String>,
}

/// Тело `POST /api/letters/batch`: общий запрос в одну УК по нескольким обращениям.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchDraftBody {
    /// Обращения: у всех должна быть одна и та же управляющая компания дома.
    pub appeal_ids: Vec<crate::common::AppealId>,
}
