//! Общее для частей карточки: что на экране, какое окно открыто, мелкие помощники.
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use dto::{AppealDetail, AppealEvent, CitizenAnswerKind, DraftKind, EventType, InspectorId};
use inspector_web_ui::prelude::*;
use wasm_bindgen::JsCast;

/// Обращение на экране. В `Arc`, чтобы части карточки не копировали его целиком.
pub(crate) type Appeal = Arc<AppealDetail>;

/// Короткое действие: у каждого своё окно с двумя-тремя полями.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionKind {
    UkAnswered,
    Knm,
    Priority,
    Problem,
    Assign,
    Close,
    /// Итог контрольного мероприятия: нарушение есть или нет.
    KnmDone,
    /// Выдать предписание (и новое — после «не исполнено»).
    Prescription,
    /// Итог проверки исполнения предписания.
    PrescriptionCheck,
}

/// Какое письмо открыть в окне письма.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LetterRequest {
    pub kind: DraftKind,
    /// Вид ответа заявителю, если его подсказал сервер; иначе окно выберет само.
    pub citizen_kind: Option<CitizenAnswerKind>,
    /// Сразу открыть поиск управляющей компании.
    pub pick_company: bool,
}

impl LetterRequest {
    pub const fn uk_request() -> Self {
        LetterRequest { kind: DraftKind::UkRequest, citizen_kind: None, pick_company: false }
    }
    pub const fn info_letter() -> Self {
        LetterRequest { kind: DraftKind::InfoLetter, citizen_kind: None, pick_company: false }
    }
    pub const fn citizen_answer(citizen_kind: Option<CitizenAnswerKind>) -> Self {
        LetterRequest { kind: DraftKind::CitizenAnswer, citizen_kind, pick_company: false }
    }
    pub const fn choose_company() -> Self {
        LetterRequest { kind: DraftKind::UkRequest, citizen_kind: None, pick_company: true }
    }
}

/// Что открыть по нажатию: окно письма или окно короткого действия.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Letter(LetterRequest),
    Action(ActionKind),
}

/// Ручки карточки: одни на все её части и окна. Живут, пока открыт экран, и переживают смену обращения.
#[derive(Clone, Copy)]
pub(crate) struct Card {
    /// Запрос карточки; `Some(None)` — обращение не выбрано.
    pub query: Query<Option<AppealDetail>>,
    /// Обращение на экране: меняется, только когда с сервера пришло что-то новое.
    pub appeal: Memo<Option<Appeal>>,
    pub letter_open: RwSignal<bool>,
    pub letter: RwSignal<LetterRequest>,
    pub action_open: RwSignal<bool>,
    pub action: RwSignal<ActionKind>,
    /// Что развёрнуто. Сбрасывается при переходе к другому обращению, но не после действия.
    pub text_open: RwSignal<bool>,
    pub answer_open: RwSignal<bool>,
    pub why_open: RwSignal<bool>,
    pub log_open: RwSignal<bool>,
    /// Кнопка, которая открыла окно: после закрытия фокус возвращается на неё.
    opener: StoredValue<Option<web_sys::HtmlElement>, LocalStorage>,
}

impl Card {
    pub fn new(query: Query<Option<AppealDetail>>) -> Self {
        Card {
            query,
            appeal: Memo::new(move |_| query.data.get().flatten().map(Arc::new)),
            letter_open: RwSignal::new(false),
            letter: RwSignal::new(LetterRequest::uk_request()),
            action_open: RwSignal::new(false),
            action: RwSignal::new(ActionKind::UkAnswered),
            text_open: RwSignal::new(false),
            answer_open: RwSignal::new(false),
            why_open: RwSignal::new(false),
            log_open: RwSignal::new(false),
            opener: StoredValue::new_local(None),
        }
    }

    /// Открыть окно. Запоминает, где был фокус.
    pub fn open(&self, target: Target) {
        let focused = document().active_element().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
        self.opener.set_value(focused);
        match target {
            Target::Letter(request) => {
                self.letter.set(request);
                self.letter_open.set(true);
            }
            Target::Action(kind) => {
                self.action.set(kind);
                self.action_open.set(true);
            }
        }
    }

    pub fn close_windows(&self) {
        self.letter_open.set(false);
        self.action_open.set(false);
    }

    /// Сервер ответил на действие обновлённой карточкой: показываем её сразу, не дожидаясь перезапроса.
    pub fn applied(&self, detail: AppealDetail) {
        self.query.data.try_set(Some(Some(detail)));
    }

    pub fn fold_all(&self) {
        for fold in [self.text_open, self.answer_open, self.why_open, self.log_open] {
            fold.set(false);
        }
    }

    /// Главная кнопка карточки: «следующий шаг» или «Вернуть в работу».
    pub fn focus_main_action() {
        let main = document().query_selector(".detail [data-main-action]").ok().flatten();
        if let Some(el) = main.and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok()) {
            let _ = el.focus();
        }
    }

    /// Окно закрылось: фокус — на кнопку, которая его открыла. Если её уже нет (карточка перерисована после
    /// действия) — на главную кнопку карточки.
    pub fn restore_focus(&self) {
        match self.opener.try_update_value(Option::take).flatten().filter(|el| el.is_connected()) {
            Some(opener) => {
                let _ = opener.focus();
            }
            None => Card::focus_main_action(),
        }
    }
}

/// Ручки карточки. Вызывается в теле компонента.
pub(crate) fn use_card() -> Card {
    expect_context::<Card>()
}

/// Можно ли работать с обращением: открыто и стоит в очереди.
pub(crate) fn can_act(a: &AppealDetail) -> bool {
    a.is_open && a.state.is_some()
}

/// Последнее действие такого вида.
pub(crate) fn last_event(a: &AppealDetail, kind: EventType) -> Option<&AppealEvent> {
    a.events.iter().rev().find(|e| e.r#type == kind)
}

/// Строка из подробностей действия; пустая, если её нет.
pub(crate) fn payload_text(e: &AppealEvent, key: &str) -> String {
    e.payload.get(key).and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// «ведёте вы» или «ведёт Инспектор 3» — для чужих обращений и соседних обращений по дому.
pub(crate) fn led_by(app: App, assignee: Option<InspectorId>) -> String {
    match assignee {
        Some(id) if id == app.inspector.get() => "ведёте вы".to_string(),
        Some(id) => format!("ведёт {}", app.inspector_name(id)),
        None => "никто не ведёт".to_string(),
    }
}

/// «ООО "УК "БалтДом"» → «ООО «УК БалтДом»»: кавычки-ёлочки, без вложенных.
pub(crate) fn company_title(name: &str) -> String {
    const QUOTES: [char; 6] = ['"', '«', '»', '“', '”', '„'];
    let Some(at) = name.find(QUOTES) else { return name.trim().to_string() };
    let head = name[..at].trim();
    let inner = name[at..].replace(QUOTES, " ").split_whitespace().collect::<Vec<_>>().join(" ");
    if head.is_empty() { format!("«{inner}»") } else { format!("{head} «{inner}»") }
}

/// «20 октября», а если год не нынешний — «29 августа 2024».
pub(crate) fn date_words_year(d: NaiveDate, today: Option<NaiveDate>) -> String {
    match today {
        Some(t) if t.year() != d.year() => format!("{} {}", format::date_words(d), d.year()),
        _ => format::date_words(d),
    }
}

/// Балл причины со знаком: «+60», «−20».
pub(crate) fn signed(points: i32) -> String {
    match points {
        p if p > 0 => format!("+{p}"),
        p if p < 0 => format!("−{}", -p),
        _ => "0".to_string(),
    }
}

pub(crate) const REASONS: [&str; 3] = ["причина", "причины", "причин"];
pub(crate) const POINTS: [&str; 3] = ["балл", "балла", "баллов"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_titles() {
        assert_eq!(company_title("ООО \"УЮТ\""), "ООО «УЮТ»");
        assert_eq!(company_title("ООО \"УК \"БалтДом\""), "ООО «УК БалтДом»");
        assert_eq!(company_title("ТСЖ Весна"), "ТСЖ Весна");
        assert_eq!(company_title("«Мой Дом-1»"), "«Мой Дом-1»");
    }

    #[test]
    fn points_and_dates() {
        assert_eq!(signed(60), "+60");
        assert_eq!(signed(-20), "−20");
        let today = NaiveDate::from_ymd_opt(2026, 11, 17);
        assert_eq!(date_words_year(NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(), today), "20 октября");
        assert_eq!(date_words_year(NaiveDate::from_ymd_opt(2024, 8, 29).unwrap(), today), "29 августа 2024");
    }
}
