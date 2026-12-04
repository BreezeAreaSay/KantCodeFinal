//! Действия инспектора: `POST /api/appeals/{id}/events` и журнал в карточке обращения.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::InspectorId;

wire_enum! {
    /// Тип действия инспектора. Названия для показа сервер отдаёт в `event_types` ответа `/api/meta`.
    pub enum EventType {
        /// Запрос в УК отправлен: статус «ждём ответ», срок — три рабочих дня. В `payload`: `body`, `to_email`.
        UkRequestSent = "uk_request_sent",
        /// В УК направлено информационное письмо: срока ответа нет. В `payload`: `body`, `to_email`.
        UkLetterSent = "uk_letter_sent",
        /// УК ответила. В `payload`: `fixed`, `note`.
        UkAnswered = "uk_answered",
        /// Ответ заявителю отправлен. В `payload`: `final`, `kind`, `body`.
        CitizenAnswered = "citizen_answered",
        /// Назначено контрольное мероприятие. В `payload`: `date`.
        KnmPlanned = "knm_planned",
        /// Приоритет изменён вручную. В `payload`: `delta`, `note`.
        PriorityAdjusted = "priority_adjusted",
        /// Тип проблемы изменён инспектором. В `payload`: `code`.
        ProblemChanged = "problem_changed",
        /// Передано другому специалисту. В `payload`: `inspector`.
        Assigned = "assigned",
        /// Обращение закрыто. В `payload`: `result`.
        Closed = "closed",
        /// Закрытое обращение возвращено в работу.
        Reopened = "reopened",
        /// Запрос в администрацию муниципалитета отправлен: срок — три рабочих дня. В `payload`: `body`, `to_email`, `to_name`.
        OmsuRequestSent = "omsu_request_sent",
        /// Администратор получил ответ УК или администрации. В `payload`: `from` (`uk` или `omsu`), `evidence`
        /// (`photo`, `act` или `none`), `note`.
        AnswerReceived = "answer_received",
        /// Администратор передал обращение инспектору. В `payload`: `inspector`, `reason` (`not_fixed` или `no_answer`).
        HandedOver = "handed_over",
        /// Итог контрольного мероприятия. В `payload`: `violation` (есть ли нарушение), `note`, `date` (день проведения:
        /// не раньше назначенной даты и не позже «сегодня»; без неё — «сегодня»).
        KnmDone = "knm_done",
        /// Выдано предписание. В `payload`: `number` (без него сервер присвоит), `requirement`, `deadline` (срок исполнения),
        /// `check_date` (день проверки исполнения; без него — срок исполнения). Сервер заводит запись в `prescriptions`
        /// с привязкой к обращению и дому и кладёт её номер в `prescription_id`.
        PrescriptionIssued = "prescription_issued",
        /// Итог проверки исполнения предписания. В `payload`: `fixed` (устранено ли), `note`, `date`; сервер сам находит
        /// действующее предписание обращения и кладёт его номер в `prescription_id`.
        PrescriptionChecked = "prescription_checked",
    }
}

/// Действие в журнале карточки обращения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppealEvent {
    /// Номер записи журнала.
    pub id: i64,
    /// Тип действия.
    pub r#type: EventType,
    /// Название действия для показа.
    pub title: String,
    /// Подробности в свободной форме; состав зависит от типа действия.
    pub payload: Value,
    /// Кто сделал.
    pub author: Option<InspectorId>,
    /// Когда («сегодня» прототипа на момент действия).
    pub date: NaiveDate,
    /// Срок, который действие поставило: ответ УК или дата проверки.
    pub due_date: Option<NaiveDate>,
}

/// Тело `POST /api/appeals/{id}/events`. Ответ — обновлённая карточка обращения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewEventBody {
    /// Тип действия.
    pub r#type: EventType,
    /// Подробности; если не переданы — пустой объект.
    #[serde(default = "empty_object")]
    pub payload: Value,
    /// Кто делает.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<InspectorId>,
}

fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}
