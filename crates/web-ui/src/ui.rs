//! Общие компоненты. Вёрстка и классы — те же, что в макетах `design/*.html`; здесь только то, в чём есть логика.
//! Простые вещи (кнопка, карточка, строка списка) пишутся прямо разметкой с классами из `design/styles/app.css`.
use crate::format::{self, Urgency};
use leptos::html;
use leptos::prelude::*;

/// Значок из общего набора (`design/icons.svg`): `<Icon name="mail"/>`. Размер: `class="icon--s"` или `"icon--l"`.
#[component]
pub fn Icon(#[prop(into)] name: String, #[prop(optional, into)] class: String) -> impl IntoView {
    view! { <svg class=format!("icon {class}") aria-hidden="true"><use_ href=format!("#i-{name}")/></svg> }
}

/// Класс точки тяжести: 3 — авария, 2 — нет услуги, 1 — содержание дома, 0 — справочный вопрос.
pub fn severity_dot(severity: u8) -> &'static str {
    match severity {
        3 => "dot dot--critical",
        2 => "dot dot--serious",
        1 => "dot",
        _ => "dot dot--hollow",
    }
}

/// Точка тяжести с подсказкой. Цвет никогда не идёт один: рядом всегда название проблемы или подпись.
#[component]
pub fn SeverityDot(severity: u8, #[prop(optional, into)] label: String) -> impl IntoView {
    view! { <span class=severity_dot(severity) title=label></span> }
}

/// Плашка тяжести: «● авария или угроза жизни».
#[component]
pub fn SeverityChip(severity: u8, #[prop(into)] label: String) -> impl IntoView {
    let class = match severity {
        3 => "chip chip--critical",
        2 => "chip chip--serious",
        _ => "chip",
    };
    view! { <span class=class><span class=severity_dot(severity)></span>{label}</span> }
}

/// Класс плашки срока по числу оставшихся дней.
pub fn due_chip_class(days: i64) -> &'static str {
    // сегодня и завтра — красная, как просроченные: отложить уже нельзя
    match format::urgency(days) {
        Urgency::Overdue => "chip chip--critical",
        Urgency::Hot if days <= 1 => "chip chip--critical",
        Urgency::Hot => "chip chip--serious",
        Urgency::Soon => "chip chip--warning",
        Urgency::Calm => "chip",
    }
}

/// Плашка срока ответа заявителю: «ответить за 2 дня», «срок вышел 3 дня назад».
#[component]
pub fn DueChip(days: i64) -> impl IntoView {
    let app = crate::ctx::use_app();
    view! { <span class=due_chip_class(days) title=move || app.today().and_then(|today| today.checked_add_signed(chrono::Duration::days(days))).map(|date| format::reply_due_hint(date, days))>{format::reply_phrase(days)}</span> }
}

/// Пометка выдуманных данных. Ставится у каждого предписания: настоящих сроков предписаний у нас нет.
#[component]
pub fn DemoTag() -> impl IntoView {
    view! { <span class="tag-demo" title="Предписания выдуманы для показа: настоящих данных о них нет">"демо"</span> }
}

/// Число с подписью (плитка). `aside` — второе, приглушённое число («в отделе»), `dot` — класс точки состояния.
#[component]
pub fn Stat(
    #[prop(into)] label: String,
    #[prop(into)] value: Signal<String>,
    #[prop(optional, into)] aside: MaybeProp<String>,
    /// Подсказка ко второму числу: «Во всём отделе».
    #[prop(optional, into)] aside_title: String,
    #[prop(optional, into)] sub: MaybeProp<String>,
    #[prop(optional, into)] dot: MaybeProp<String>,
) -> impl IntoView {
    view! {
        <div class="card stat">
            <div class="stat__label">{move || dot.get().map(|d| view! { <span class=d></span> })}{label}</div>
            <div class="stat__row">
                <span class="stat__value">{move || value.get()}</span>
                {move || aside.get().map(|a| view! { <span class="stat__aside" title=aside_title.clone()>{a}</span> })}
            </div>
            {move || sub.get().map(|s| view! { <div class="stat__sub">{s}</div> })}
        </div>
    }
}

/// Полоса шкалы: заполнение `value` из `max`, необязательная черта `tick` (например, среднее по отделу).
/// `serious` красит полосу в цвет перегруза.
#[component]
pub fn MeterBar(value: f64, max: f64, #[prop(optional)] tick: Option<f64>, #[prop(optional)] serious: bool) -> impl IntoView {
    let pct = |v: f64| if max > 0.0 { (v / max * 100.0).clamp(0.0, 100.0) } else { 0.0 };
    view! {
        <div class=if serious { "meter--serious" } else { "" }>
            <div class="meter__track">
                <div class="meter__fill" style=format!("width:{:.1}%", pct(value))></div>
                {tick.map(|t| view! { <div class="meter__tick" style=format!("left:{:.1}%", pct(t))></div> })}
            </div>
        </div>
    }
}

/// «Загрузка…» — пока данные не пришли в первый раз.
#[component]
pub fn Loading(#[prop(optional, into)] text: String) -> impl IntoView {
    let text = if text.is_empty() { "Загрузка…".to_string() } else { text };
    view! { <div class="state" role="status">{text}</div> }
}

/// Ошибка загрузки или сохранения.
#[component]
pub fn ErrorBox(#[prop(into)] message: String) -> impl IntoView {
    view! { <div class="state state--error" role="alert"><Icon name="circle-alert"/>{message}</div> }
}

/// Пустое состояние: что здесь будет и что сделать.
#[component]
pub fn EmptyState(children: Children) -> impl IntoView {
    view! { <div class="state">{children()}</div> }
}

/// Окно поверх экрана. Закрывается крестиком, клавишей Esc и щелчком мимо окна (если нажатие началось тоже мимо).
///
/// ```ignore
/// let open = RwSignal::new(false);
/// view! { <Modal open=open title="Запрос в управляющую компанию">"…"</Modal> }
/// ```
#[component]
pub fn Modal(
    open: RwSignal<bool>,
    #[prop(into)] title: Signal<String>,
    #[prop(optional)] wide: bool,
    children: ChildrenFn,
    #[prop(optional, into)] footer: Option<ViewFnOnce>,
) -> impl IntoView {
    let dialog = NodeRef::<html::Dialog>::new();
    let pressed_outside = StoredValue::new(false);
    Effect::new(move |_| {
        let Some(d) = dialog.get() else { return };
        if open.get() {
            if !d.open() {
                let _ = d.show_modal();
            }
        } else if d.open() {
            d.close();
        }
    });
    let is_backdrop = move |target: Option<web_sys::EventTarget>| {
        let d: Option<web_sys::EventTarget> = dialog.get_untracked().map(|d| d.into());
        target.is_some() && target == d
    };
    let footer = footer.map(|f| f.run());
    view! {
        <dialog
            node_ref=dialog
            class=if wide { "modal modal--wide" } else { "modal" }
            on:close=move |_| open.set(false)
            on:mousedown=move |e| pressed_outside.set_value(is_backdrop(e.target()))
            on:click=move |e| {
                if pressed_outside.get_value() && is_backdrop(e.target()) {
                    open.set(false);
                }
            }
        >
            <div class="modal__head">
                <h2 class="modal__title">{move || title.get()}</h2>
                <button class="iconbtn" aria-label="Закрыть" on:click=move |_| open.set(false)><Icon name="x"/></button>
            </div>
            <div class="modal__body"><Show when=move || open.get()>{children()}</Show></div>
            {footer.map(|f| view! { <div class="modal__foot">{f}</div> })}
        </dialog>
    }
}

/// Поле формы с подписью и пояснением под ним.
#[component]
pub fn Field(#[prop(into)] label: String, #[prop(optional, into)] hint: String, children: Children) -> impl IntoView {
    view! {
        <label class="field">
            <span class="field__label">{label}</span>
            {children()}
            {(!hint.is_empty()).then(|| view! { <span class="field__hint">{hint}</span> })}
        </label>
    }
}

/// Положить текст в буфер обмена. Возвращает `false`, если браузер не дал.
/// Буфер доступен только на https и на localhost: на обычном http его нет вовсе, и это не должно ронять экран.
pub async fn copy_to_clipboard(text: &str) -> bool {
    let navigator = window().navigator();
    let has_clipboard = js_sys::Reflect::get(&navigator, &wasm_bindgen::JsValue::from_str("clipboard")).map(|v| v.is_object()).unwrap_or(false);
    if !has_clipboard {
        return false;
    }
    wasm_bindgen_futures::JsFuture::from(navigator.clipboard().write_text(text)).await.is_ok()
}
