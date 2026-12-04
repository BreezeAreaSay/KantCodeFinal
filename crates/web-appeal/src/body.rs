//! Средняя часть карточки: что пишет заявитель, почему такой приоритет, журнал действий.
use dto::{AppealEvent, EventType, Meta};
use inspector_web_ui::prelude::*;
use leptos::html;

use crate::model::{ActionKind, Appeal, POINTS, REASONS, Target, can_act, company_title, payload_text, signed, use_card};

/// Текст в рамке. Длиннее шести строк — свёрнут, с кнопкой «Показать полностью».
#[component]
fn Quote(#[prop(into)] text: String, open: RwSignal<bool>) -> impl IntoView {
    let inner = NodeRef::<html::Div>::new();
    let long = RwSignal::new(false);
    // длину меряем по свёрнутому тексту: обрезан — значит, есть что раскрывать
    Effect::new(move |_| {
        let Some(el) = inner.get() else { return };
        if !open.get() {
            request_animation_frame(move || {
                long.try_set(el.scroll_height() > el.client_height() + 1);
            });
        }
    });
    view! {
        <div class="quote"><div node_ref=inner class:clamp=move || !open.get()>{text}</div></div>
        <Show when=move || long.get() || open.get()>
            <button class="more" aria-expanded=move || open.get().to_string() on:click=move |_| open.update(|o| *o = !*o)>
                {move || if open.get() { "Свернуть" } else { "Показать полностью" }}
                <Icon name="chevron-down" class="icon--s"/>
            </button>
        </Show>
    }
}

/// «Что пишет заявитель» и, у старых обращений, «Ответ ведомства».
#[component]
pub(crate) fn Text(appeal: Appeal) -> impl IntoView {
    let card = use_card();
    let a = appeal;
    let from: Vec<String> =
        [a.applicant.clone(), a.apartment.as_ref().map(|n| format!("кв. {n}"))].into_iter().flatten().filter(|s| !s.trim().is_empty()).collect();
    let text = a.description.trim().to_string();
    view! {
        <div>
            <div class="block__title">
                "Что пишет заявитель"
                {(!from.is_empty()).then(|| view! { <span class="block__aside">{from.join(" · ")}</span> })}
            </div>
            {if text.is_empty() {
                view! { <p class="secondary">"Текста в обращении нет."</p> }.into_any()
            } else {
                view! { <Quote text=text open=card.text_open/> }.into_any()
            }}
        </div>
        {a.answer.clone().filter(|t| !t.trim().is_empty()).map(|answer| view! {
            <div>
                <div class="block__title">"Ответ ведомства"</div>
                <Quote text=answer open=card.answer_open/>
            </div>
        })}
    }
}

/// «Почему такой приоритет»: три первые причины; остальные, норматив и происхождение типа — по запросу.
#[component]
pub(crate) fn Why(appeal: Appeal) -> impl IntoView {
    let card = use_card();
    let a = appeal;
    let Some(state) = a.state.clone() else { return ().into_any() };
    let active = can_act(&a);
    let reasons = StoredValue::new(state.reasons);
    let rest = reasons.with_value(Vec::len).saturating_sub(3);
    let more = if rest > 0 { format!("Ещё {} и норматив", format::count(rest as i64, REASONS)) } else { "Норматив и тип проблемы".to_string() };
    let open = card.why_open;

    let p = a.problem.clone();
    let determined = match p.determined_by.as_deref() {
        Some("правила") => "Тип проблемы определён правилами".to_string(),
        Some("модель") => "Тип проблемы определён моделью".to_string(),
        Some("инспектор") => "Тип проблемы определён инспектором".to_string(),
        Some(other) => format!("Тип проблемы определён так: {other}"),
        None => "Кем определён тип проблемы, неизвестно".to_string(),
    };
    let norm = StoredValue::new((p.norm_text.trim().to_string(), p.norm_source.trim().to_string(), p.norm_verified, determined));
    view! {
        <div>
            <div class="block__title">
                "Почему такой приоритет"
                <span class="block__aside num">{format::count(i64::from(state.score), POINTS)}</span>
            </div>
            <ul class="why">
                {move || {
                    let shown = if open.get() { usize::MAX } else { 3 };
                    reasons.with_value(|list| list.iter().take(shown).map(|r| {
                        // предписания в прототипе выдуманы: помечаем и здесь
                        let demo = (r.code == "prescription").then(|| view! { " "<DemoTag/> });
                        view! { <li><span class="why__pts">{signed(r.points)}</span><span>{r.text.clone()}{demo}</span></li> }
                    }).collect_view())
                }}
            </ul>
            <Show when=move || open.get()>
                {norm.with_value(|(text, source, verified, determined)| view! {
                    <div class="norm">
                        {if text.is_empty() {
                            view! { <p>"Для этого типа проблемы нормативный срок не задан."</p> }.into_any()
                        } else {
                            view! {
                                <p>
                                    <span class="muted">"Нормативный срок: "</span>{text.clone()}
                                    {(!*verified).then(|| view! { " "<span class="chip chip--warning">"требует сверки"</span> })}
                                </p>
                                {(!source.is_empty()).then(|| view! { <p class="muted">{format!("Источник: {source}")}</p> })}
                            }.into_any()
                        }}
                        <p>
                            {determined.clone()}
                            {active.then(|| view! {
                                " · "<button class="linkmore" on:click=move |_| card.open(Target::Action(ActionKind::Problem))>"Исправить"</button>
                            })}
                        </p>
                    </div>
                })}
            </Show>
            <button class="more" aria-expanded=move || open.get().to_string() on:click=move |_| open.update(|o| *o = !*o)>
                {move || if open.get() { "Свернуть".to_string() } else { more.clone() }}
                <Icon name="chevron-down" class="icon--s"/>
            </button>
        </div>
    }
    .into_any()
}

/// Примечание к записи журнала: собирается из того, что сохранил сервер.
fn event_note(e: &AppealEvent, meta: Option<&Meta>, app: App) -> String {
    let text = |key: &str| payload_text(e, key);
    let flag = |key: &str| e.payload.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut parts: Vec<String> = Vec::new();
    match e.r#type {
        EventType::UkRequestSent | EventType::UkLetterSent | EventType::OmsuRequestSent => {
            let to: Vec<String> = [company_title(&text("to_name")), text("to_email")].into_iter().filter(|s| !s.is_empty()).collect();
            if !to.is_empty() {
                parts.push(format!("Кому: {}", to.join(", ")));
            }
            if let Some(due) = e.due_date {
                parts.push(format!("Срок ответа — до {}", format::date_full(due)));
            }
        }
        EventType::UkAnswered => parts.push(if flag("fixed") { "Нарушение устранено" } else { "Нарушение не устранено" }.to_string()),
        EventType::CitizenAnswered => {
            parts.push(if flag("final") { "Итоговый ответ" } else { "Промежуточный ответ" }.to_string());
            let kind = text("kind").parse::<dto::CitizenAnswerKind>().ok();
            if let Some(label) = kind.and_then(|k| meta?.citizen_answer_kinds.get(&k).cloned()) {
                parts.push(label);
            }
        }
        EventType::KnmPlanned => {
            if let Some(date) = e.due_date {
                parts.push(format!("Дата проверки — {}", format::date_full(date)));
            }
        }
        EventType::PriorityAdjusted => {
            let delta = e.payload.get("delta").and_then(|v| v.as_i64()).unwrap_or(0);
            if delta != 0 {
                parts.push(format!("{} на {}", if delta > 0 { "Поднято" } else { "Опущено" }, delta.abs()));
            }
        }
        EventType::ProblemChanged => {
            let code = text("code");
            let label = meta.and_then(|m| m.problem_types.iter().find(|t| t.code == code).map(|t| t.label.clone())).unwrap_or(code);
            if !label.is_empty() {
                parts.push(format!("Новый тип: {label}"));
            }
        }
        EventType::Assigned => {
            if let Some(to) = e.payload.get("inspector").and_then(|v| v.as_i64()) {
                parts.push(format!("Кому: {}", app.inspector_name(to as dto::InspectorId)));
            }
        }
        EventType::Closed => {
            if !text("result").is_empty() {
                parts.push(text("result"));
            }
        }
        EventType::Reopened => {}
        EventType::AnswerReceived => {
            parts.push(if text("from") == "omsu" { "Ответ администрации" } else { "Ответ УК" }.to_string());
            parts.push(match text("evidence").as_str() {
                "photo" => "Доказательства: фото",
                "act" => "Доказательства: акт",
                _ => "Доказательств нет",
            }.to_string());
        }
        EventType::KnmDone => {
            parts.push(if flag("violation") { "Нарушение выявлено" } else { "Нарушений не выявлено" }.to_string());
            let held = text("date").parse::<chrono::NaiveDate>().ok();
            if let Some(date) = held {
                parts.push(format!("Проверка проведена {}", format::date_full(date)));
            }
        }
        EventType::PrescriptionIssued => {
            if !text("number").is_empty() {
                parts.push(format!("Предписание № {}", text("number")));
            }
            if let Ok(date) = text("deadline").parse::<chrono::NaiveDate>() {
                parts.push(format!("Срок исполнения — до {}", format::date_full(date)));
            }
            if let Some(date) = e.due_date {
                parts.push(format!("Проверка исполнения — {}", format::date_full(date)));
            }
            if !text("requirement").is_empty() {
                parts.push(text("requirement"));
            }
        }
        EventType::PrescriptionChecked => {
            parts.push(if flag("fixed") { "Предписание исполнено, нарушение устранено" } else { "Предписание не исполнено" }.to_string());
        }
        EventType::HandedOver => {
            if let Some(to) = e.payload.get("inspector").and_then(|v| v.as_i64()) {
                parts.push(format!("Кому: {}", app.inspector_name(to as dto::InspectorId)));
            }
            parts.push(if text("reason") == "no_answer" { "Ответа в срок нет" } else { "Нарушение не устранено" }.to_string());
        }
    }
    if !text("note").is_empty() {
        parts.push(text("note"));
    }
    parts.iter().map(|s| s.trim_end_matches('.')).collect::<Vec<_>>().join(". ")
}

/// «Журнал действий (N)»: свёрнут, пока не попросят. Новые записи сверху.
#[component]
pub(crate) fn Journal(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    let card = use_card();
    let total = appeal.events.len();
    if total == 0 {
        return ().into_any();
    }
    let open = card.log_open;
    view! {
        <div>
            <button class="more more--head" aria-expanded=move || open.get().to_string() on:click=move |_| open.update(|o| *o = !*o)>
                {format!("Журнал действий ({total})")}
                <Icon name="chevron-down" class="icon--s"/>
            </button>
            <Show when=move || open.get()>
                <ul class="tl log">
                    {
                        let appeal = appeal.clone();
                        move || app.meta.data.with(|meta| appeal.events.iter().rev().map(|e| {
                            let note = event_note(e, meta.as_ref(), app);
                            let letter = payload_text(e, "body");
                            let author = e.author.map(|id| app.inspector_name(id));
                            view! {
                                <li>
                                    <time>{format::date_short(e.date)}</time>
                                    <div>
                                        <div>{e.title.clone()}{author.map(|name| view! { <span class="muted">{format!(" · {name}")}</span> })}</div>
                                        {(!note.is_empty()).then(|| view! { <div class="secondary">{note}</div> })}
                                        {(!letter.is_empty()).then(|| view! {
                                            <details class="log__letter"><summary>"Текст письма"</summary><div class="quote">{letter}</div></details>
                                        })}
                                    </div>
                                </li>
                            }
                        }).collect_view())
                    }
                </ul>
            </Show>
        </div>
    }
    .into_any()
}
