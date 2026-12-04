//! Карточка обращения (`GET /api/appeals/{id}`) и новое обращение (`POST /api/appeals`).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::common::{AppealId, ChainStatus, CitizenStatus, HouseId, InspectorId, ProblemRef, Reason, Severity, UkStatus};
use crate::draft::{CitizenAnswerKind, DraftKind};
use crate::events::AppealEvent;
use crate::house::{HouseSummary, TimelineItem};

/// Карточка обращения. Её же возвращают создание обращения и действие инспектора.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppealDetail {
    /// Номер обращения.
    pub id: AppealId,
    /// Дата поступления.
    pub received: NaiveDate,
    /// Канал: ПОС, ГИС ЖКХ, ЦУР, почта, ввод вручную.
    pub source: String,
    /// Раздел из выгрузки, например «Многоквартирные дома».
    pub subject: Option<String>,
    /// Тема обращения из выгрузки.
    pub topic: Option<String>,
    /// Адрес, как он написан в обращении.
    pub address: Option<String>,
    /// Номер квартиры, вынутый из текста или адреса.
    pub apartment: Option<String>,
    /// Заявитель.
    pub applicant: Option<String>,
    /// Полный текст обращения.
    pub description: String,
    /// Ответ заявителю из выгрузки: есть у старых закрытых обращений.
    pub answer: Option<String>,
    /// Открыто ли обращение.
    pub is_open: bool,
    /// Кто ведёт. На этапе администратора это предварительный инспектор округа.
    pub assignee: Option<InspectorId>,
    /// Этап: у администратора или у инспектора.
    pub stage: crate::inbox::AppealStage,
    /// Тип проблемы с нормативом.
    pub problem: AppealProblem,
    /// Приоритет и статусы; `null` у обращений, для которых состояние не считалось (старые закрытые).
    pub state: Option<AppealState>,
    /// Подсказки инспектору.
    pub hints: Vec<Hint>,
    /// Действия по этому обращению от старых к новым.
    pub events: Vec<AppealEvent>,
    /// Дом; `null`, если обращение к дому не привязалось.
    pub house: Option<HouseSummary>,
    /// Лента дома без самого обращения: последние 40 записей от новых к старым.
    pub house_timeline: Vec<TimelineItem>,
    /// Другие открытые обращения по тому же дому, от большего балла к меньшему. Вторая версия.
    pub related_open: Vec<RelatedAppeal>,
    /// Следующий шаг — главная кнопка карточки; `null`, если обращение закрыто. Вторая версия.
    pub next_step: Option<NextStep>,
    /// Только в ответе на создание обращения: что из персональных данных найдено в тексте и сколько раз.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_data_found: Option<BTreeMap<String, i64>>,
}

/// Тип проблемы в карточке обращения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppealProblem {
    /// Код типа; `topic`, если тип не определён и взята тема обращения.
    pub code: String,
    /// Название.
    pub label: String,
    /// Тяжесть типа вне сезона.
    pub severity: Severity,
    /// Нормативный срок устранения в днях.
    pub norm_days: Option<i32>,
    /// Норматив словами.
    pub norm_text: String,
    /// Срок сверен с документом.
    pub norm_verified: bool,
    /// Документ, из которого взят норматив.
    pub norm_source: String,
    /// Проблема в конкретной квартире: её номер нужен в письме.
    pub apartment: bool,
    /// По чему определён тип: «сохранено», «текст» или «тема».
    pub matched_by: String,
    /// Кусок текста, по которому сработало правило.
    pub matched_fragment: String,
    /// Кто определил тип: правила, модель или инспектор.
    pub determined_by: Option<String>,
    /// Суть обращения для письма от модели.
    pub about: Option<String>,
}

/// Приоритет и статусы обращения: то же, что в строке очереди.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppealState {
    /// Балл приоритета.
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
}

/// Подсказка инспектору.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hint {
    /// Код: `prescription_same`, `others`, `no_uk`, `norm_unverified`; во второй версии ещё
    /// `house_request_pending` и `house_knm_planned`.
    pub code: String,
    /// Текст подсказки.
    pub text: String,
    /// Готовые параметры черновика, если подсказка предлагает письмо.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggest: Option<HintSuggest>,
}

/// Какой черновик предлагает подсказка.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HintSuggest {
    /// Вид письма.
    pub draft: DraftKind,
    /// Вид ответа заявителю.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citizen_kind: Option<CitizenAnswerKind>,
}

/// Другое открытое обращение по тому же дому (`related_open`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelatedAppeal {
    /// Номер обращения.
    pub id: AppealId,
    /// Дата поступления.
    pub received: NaiveDate,
    /// Тип проблемы.
    pub problem: ProblemRef,
    /// Тип проблемы совпадает с типом обращения, чью карточку смотрят.
    pub same_problem: bool,
    /// Кто ведёт.
    pub assignee: Option<InspectorId>,
    /// Тяжесть.
    pub severity: Severity,
    /// Дней до срока ответа заявителю.
    pub days_left: i32,
    /// Статус дорожки УК.
    pub uk_status: UkStatus,
    /// До какого дня ждём ответ УК.
    pub uk_due: Option<NaiveDate>,
    /// Статус дорожки заявителя.
    pub citizen_status: CitizenStatus,
    /// Дата назначенного контрольного мероприятия.
    pub knm_date: Option<NaiveDate>,
}

/// Один следующий шаг по обращению.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NextStep {
    /// Что делать.
    pub code: NextStepCode,
    /// Надпись на кнопке.
    pub title: String,
    /// Почему именно этот шаг.
    pub why: String,
}

wire_enum! {
    /// Код следующего шага.
    pub enum NextStepCode {
        /// Закрыть обращение: итоговый ответ отправлен.
        Closed = "closed",
        /// Отметить ответ управляющей компании.
        UkAnswered = "uk_answered",
        /// Назначить проверку.
        KnmPlanned = "knm_planned",
        /// Выбрать управляющую компанию: в реестре она не найдена.
        ChooseUk = "choose_uk",
        /// Ответить заявителю.
        CitizenAnswer = "citizen_answer",
        /// Запросить управляющую компанию.
        UkRequest = "uk_request",
        /// Отметить итог контрольного мероприятия: нарушение есть или нет.
        KnmDone = "knm_done",
        /// Выдать предписание со сроком.
        PrescriptionIssue = "prescription_issue",
        /// Проверить исполнение предписания и отметить итог.
        PrescriptionCheck = "prescription_check",
    }
}

/// Тело `POST /api/appeals`: новое обращение.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NewAppealBody {
    /// Текст обращения.
    pub text: String,
    /// Адрес, как в обращениях: «ул. Ленина, д. 15».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Дом, если он уже выбран из реестра.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_id: Option<HouseId>,
    /// Код муниципалитета; без него сервер берёт Калининград, `27701000`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub municipality: Option<String>,
    /// Заявитель.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applicant: Option<String>,
    /// Тема; без неё берётся название типа проблемы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Канал; без него — «ввод вручную».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Кому назначить; без него — специалисту № 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<InspectorId>,
}
