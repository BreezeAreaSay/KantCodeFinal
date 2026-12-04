//! Шапка карточки и «следующий шаг»: единственная главная кнопка экрана и меню остальных действий.
use chrono::NaiveDate;
use dto::{AppealDetail, CitizenStatus, EventType, NewEventBody, NextStepCode};
use inspector_web_ui::prelude::*;
use leptos::html;
use serde_json::json;
use wasm_bindgen::JsCast;

use crate::model::{
    ActionKind, Appeal, Card, LetterRequest, Target, can_act, date_words_year, last_event, led_by, payload_text, use_card,
};

/// Срок инспектора в шапке: пока проверка не назначена — дата, к которой её нужно организовать; назначена — её дата.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InspectChip {
    /// Организовать до этой даты; дней до неё (отрицательное — срок вышел).
    Due(NaiveDate, i64),
    /// Проверка уже назначена на эту дату.
    Planned(NaiveDate),
}

/// `None` — проверка уже проведена (цепочка предписания началась): срок организовать её выполнен, плашки нет.
fn inspect_chip(state: &dto::AppealState) -> Option<InspectChip> {
    match state.knm_date {
        Some(date) => Some(InspectChip::Planned(date)),
        None if state.chain != dto::ChainStatus::NoChain => None,
        None => Some(InspectChip::Due(state.inspect_due, i64::from(state.inspect_days_left))),
    }
}

/// Над заголовком — номер, канал и дата; под ним — тяжесть, оба срока (проверку организовать, ответить заявителю),
/// адрес и кто ведёт, если не вы.
#[component]
pub(crate) fn Head(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    let a = appeal;
    let received = a.received;
    let (severity, own_label) = match &a.state {
        Some(s) => (s.severity, Some(s.severity_label.clone())),
        None => (a.problem.severity, None),
    };
    // после итогового ответа срок уже ни о чём не говорит
    let due = a.state.as_ref().filter(|s| a.is_open && s.citizen_status != CitizenStatus::Final).map(|s| (s.reply_due, i64::from(s.days_left)));
    // срок инспектора виден, пока обращение открыто: до назначения — когда организовать проверку, после — её дата
    // у обращения на этапе администратора срока проверки инспектору нет
    let inspect = a.state.as_ref().filter(|_| a.is_open && a.stage == dto::AppealStage::Inspector).and_then(inspect_chip);
    let address = a.address.as_deref().map(format::address_short).filter(|s| !s.is_empty());
    let here = routes::here();
    let place = match (&a.house, address) {
        (Some(h), address) => {
            let text = address.unwrap_or_else(|| format::address_short(&h.address));
            let id = h.id;
            view! { <A href=move || routes::with_back(&routes::house(id), &here.get())>{text}</A> }.into_any()
        }
        (None, Some(address)) => view! { <span>{address}</span> }.into_any(),
        (None, None) => view! { <span>"адрес не указан"</span> }.into_any(),
    };
    let (assignee, is_open) = (a.assignee, a.is_open);
    let inspection = a.state.as_ref().and_then(|state| state.knm_date);
    let foreign = move || is_open && assignee != Some(app.inspector.get());
    view! {
        <header class="detail__head">
            <div class="detail__over">
                <span>{format!("Обращение № {}", a.id)}</span>
                <span>"·"</span>
                <span>{a.source.clone()}</span>
                <span>"·"</span>
                <span>{move || format!("поступило {}", date_words_year(received, app.today()))}</span>
            </div>
            <h1 class="detail__title">{a.problem.label.clone()}</h1>
            <div class="detail__meta">
                {move || {
                    let label = own_label.clone().unwrap_or_else(|| app.severity_label(severity));
                    view! { <SeverityChip severity=severity.get() label=label/> }
                }}
                {inspect.map(|chip| match chip {
                    InspectChip::Due(date, days) => view! {
                        <span class=due_chip_class(days)>
                            <Icon name="calendar" class="icon--s"/>
                            {format!("проверку организовать до {} · {}", format::date_words(date), format::days_left_short(days))}
                        </span>
                    }.into_any(),
                    InspectChip::Planned(date) => view! {
                        <span class="chip chip--outline">
                            <Icon name="calendar" class="icon--s"/>
                            {format!("проверка назначена на {}", format::date_words(date))}
                        </span>
                    }.into_any(),
                })}
                {due.map(|(date, days)| view! {
                    <span class=due_chip_class(days)>
                        <Icon name="clock" class="icon--s"/>
                        {format!("ответ заявителю до {} · {}", format::date_words(date), format::days_left_short(days))}
                    </span>
                })}
                {place}
                {move || foreign().then(|| view! {
                    <span class="chip chip--outline"><Icon name="user-round" class="icon--s"/>{led_by(app, assignee)}</span>
                })}
            </div>
            {inspection.map(|date| view! {
                <A href=move || {
                    let mut href = routes::visit_day(date);
                    if assignee != Some(app.inspector.get()) {
                        href.push_str("&scope=all");
                    }
                    routes::with_back(&href, &here.get())
                } attr:class="detail__visit linkmore">
                    <Icon name="route"/>{format!("Открыть выезды на {}", format::date_words(date))}
                </A>
            })}
        </header>
    }
}

/// Главная кнопка по коду шага: значок, надпись и что она открывает.
pub(crate) fn main_action(code: NextStepCode) -> (&'static str, &'static str, Target) {
    match code {
        NextStepCode::UkRequest => ("mail", "Открыть письмо", Target::Letter(LetterRequest::uk_request())),
        NextStepCode::UkAnswered => ("check", "Отметить ответ", Target::Action(ActionKind::UkAnswered)),
        NextStepCode::KnmPlanned => ("calendar", "Назначить проверку", Target::Action(ActionKind::Knm)),
        NextStepCode::CitizenAnswer => ("mail", "Открыть ответ", Target::Letter(LetterRequest::citizen_answer(None))),
        NextStepCode::ChooseUk => ("search", "Выбрать компанию", Target::Letter(LetterRequest::choose_company())),
        NextStepCode::Closed => ("circle-check", "Закрыть обращение", Target::Action(ActionKind::Close)),
        NextStepCode::KnmDone => ("flag", "Отметить итог", Target::Action(ActionKind::KnmDone)),
        NextStepCode::PrescriptionIssue => ("file-text", "Выдать предписание", Target::Action(ActionKind::Prescription)),
        NextStepCode::PrescriptionCheck => ("check", "Отметить итог проверки", Target::Action(ActionKind::PrescriptionCheck)),
    }
}

/// Меню «Другое действие»: `None` — черта между группами.
const MENU: [Option<(&str, &str, Target)>; 14] = [
    Some(("mail", "Запрос в УК", Target::Letter(LetterRequest::uk_request()))),
    Some(("file-text", "Информационное письмо", Target::Letter(LetterRequest::info_letter()))),
    Some(("check", "Отметить ответ УК", Target::Action(ActionKind::UkAnswered))),
    Some(("calendar", "Назначить проверку", Target::Action(ActionKind::Knm))),
    Some(("flag", "Итог проверки", Target::Action(ActionKind::KnmDone))),
    Some(("file-text", "Выдать предписание", Target::Action(ActionKind::Prescription))),
    Some(("check", "Итог проверки исполнения", Target::Action(ActionKind::PrescriptionCheck))),
    Some(("message-square-text", "Ответ заявителю", Target::Letter(LetterRequest::citizen_answer(None)))),
    None,
    Some(("flag", "Изменить приоритет", Target::Action(ActionKind::Priority))),
    Some(("pencil", "Исправить тип проблемы", Target::Action(ActionKind::Problem))),
    Some(("shuffle", "Передать обращение", Target::Action(ActionKind::Assign))),
    None,
    Some(("circle-check", "Закрыть обращение", Target::Action(ActionKind::Close))),
];

/// Соседний пункт меню: вперёд или назад, через черту.
fn sibling_item(from: &web_sys::Element, forward: bool) -> Option<web_sys::HtmlElement> {
    let mut at = from.clone();
    loop {
        at = if forward { at.next_element_sibling()? } else { at.previous_element_sibling()? };
        if at.class_name().contains("menu__item") {
            return at.dyn_into().ok();
        }
    }
}

/// «Следующий шаг» целиком приходит с сервера: здесь только показ и то, какое окно открывает кнопка.
/// У закрытого обращения на этом месте спокойная плашка.
#[component]
pub(crate) fn NextStep(appeal: Appeal) -> impl IntoView {
    if !can_act(&appeal) {
        return view! { <Closed appeal=appeal/> }.into_any();
    }
    let card = use_card();
    let menu_open = RwSignal::new(false);
    let menu_button = NodeRef::<html::Button>::new();
    let menu = NodeRef::<html::Div>::new();

    // меню открылось — фокус на первый пункт, дальше стрелками
    Effect::new(move |_| {
        if menu_open.get() {
            request_animation_frame(move || {
                let first = menu.get_untracked().and_then(|m| m.query_selector(".menu__item").ok().flatten());
                if let Some(el) = first.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
                    let _ = el.focus();
                }
            });
        }
    });
    let close_menu = move || {
        menu_open.set(false);
        if let Some(b) = menu_button.get_untracked() {
            let _ = b.focus();
        }
    };
    let on_menu_key = move |e: web_sys::KeyboardEvent| {
        let key = e.key();
        if key == "Escape" {
            e.prevent_default();
            e.stop_propagation();
            close_menu();
            return;
        }
        let forward = match key.as_str() {
            "ArrowDown" => true,
            "ArrowUp" => false,
            _ => return,
        };
        e.prevent_default();
        if let Some(next) = document().active_element().and_then(|at| sibling_item(&at, forward)) {
            let _ = next.focus();
        }
    };

    let step = appeal.next_step.clone();
    let primary = step.as_ref().map(|s| main_action(s.code));
    let (what, why) = match step {
        Some(s) => (s.title, s.why),
        None => ("Выберите действие".to_string(), "Сервер не подсказал следующий шаг по этому обращению.".to_string()),
    };
    view! {
        <div class="next">
            <div class="next__text">
                <div class="next__label">"Следующий шаг"</div>
                <div class="next__what">{what}</div>
                <div class="next__why">{why}</div>
            </div>
            // кнопки держатся вместе: в узком столбце уходят под текст парой
            <div class="next__actions">
                <div class="menu-wrap">
                    <button class="btn" node_ref=menu_button aria-haspopup="menu" aria-expanded=move || menu_open.get().to_string()
                        on:click=move |_| menu_open.update(|o| *o = !*o)>
                        "Другое действие"<Icon name="chevron-down" class="icon--s"/>
                    </button>
                    <Show when=move || menu_open.get()>
                        <div class="menu-backdrop" on:click=move |_| close_menu()></div>
                        <div class="menu" role="menu" aria-label="Другое действие" node_ref=menu on:keydown=on_menu_key>
                            {MENU.into_iter().map(|item| match item {
                                Some((icon, label, target)) => view! {
                                    <button class="menu__item" role="menuitem" on:click=move |_| {
                                        // фокус возвращаем на кнопку меню: пункта после закрытия уже нет
                                        close_menu();
                                        card.open(target);
                                    }>
                                        <Icon name=icon/>{label}
                                    </button>
                                }.into_any(),
                                None => view! { <div class="menu__sep" role="separator"></div> }.into_any(),
                            }).collect_view()}
                        </div>
                    </Show>
                </div>
                {primary.map(|(icon, label, target)| view! {
                    <button class="btn btn--primary btn--l" data-main-action="" on:click=move |_| card.open(target)>
                        <Icon name=icon/>{label}
                    </button>
                })}
            </div>
        </div>
    }
    .into_any()
}

/// Чем закончилось обращение, закрытое в этой системе: дата, итог и примечание из действия «закрыто».
fn closing(a: &AppealDetail) -> Option<(chrono::NaiveDate, String)> {
    let e = last_event(a, EventType::Closed)?;
    let (result, note) = (payload_text(e, "result"), payload_text(e, "note"));
    let mut text = result.trim_end_matches('.').to_string();
    if !note.is_empty() {
        if !text.is_empty() {
            text.push_str(". ");
        }
        text.push_str(note.trim_end_matches('.'));
    }
    Some((e.date, text))
}

/// Плашка вместо «следующего шага»: обращение закрыто или не стоит в очереди.
#[component]
fn Closed(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    let card = use_card();
    let reopen = Mutation::new();
    let a = appeal;
    let id = a.id;
    if a.is_open {
        // открыто, но состояние для него не считалось: действовать не с чем
        return view! {
            <div class="banner">
                <Icon name="info"/>
                <div><b>"Обращение не стоит в очереди."</b>" Приоритет и следующий шаг для него не посчитаны, поэтому действий здесь нет."</div>
            </div>
        }
        .into_any();
    }
    let body = match closing(&a) {
        // закрыли здесь: можно вернуть
        Some((date, result)) => view! {
            <div class="banner">
                <Icon name="circle-check"/>
                <div class="banner__text">
                    <b>{move || format!("Обращение закрыто {}.", date_words_year(date, app.today()))}</b>
                    {(!result.is_empty()).then(|| format!(" Чем закончилось: {result}."))}
                </div>
                <button class="btn" data-main-action="" disabled=move || reopen.busy.get() on:click=move |_| {
                    let author = app.inspector.get_untracked();
                    let url = format!("/api/appeals/{id}/events");
                    let body = NewEventBody { r#type: EventType::Reopened, payload: json!({}), author: Some(author) };
                    reopen.run(async move { api::post::<AppealDetail, _>(&url, &body).await }, move |detail| {
                        card.applied(detail);
                        reopen.toaster.show("Обращение возвращено в работу");
                        // кнопки «Вернуть в работу» больше нет: фокус — на новый следующий шаг
                        request_animation_frame(Card::focus_main_action);
                    });
                }>
                    <Icon name="undo-2"/>"Вернуть в работу"
                </button>
            </div>
        }
        .into_any(),
        // старое обращение из выгрузки: закрыто ответом ведомства, действий нет
        None => {
            let how = if a.answer.is_some() { " Заявителю ответило ведомство: ответ ниже." } else { "" };
            view! {
                <div class="banner">
                    <Icon name="circle-check"/>
                    <div class="banner__text">
                        <b>"Обращение закрыто."</b>{how}" Оно из выгрузки и хранится для истории дома: действий по нему нет."
                    </div>
                </div>
            }
            .into_any()
        }
    };
    view! {
        {body}
        {move || reopen.error.get().map(|e| view! { <ErrorBox message=e/> })}
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(knm_date: Option<&str>) -> dto::AppealState {
        serde_json::from_value(json!({
            "score": 40, "severity": 2, "severity_label": "нет услуги", "days_left": 20, "reply_due": "2026-12-09",
            "inspect_due": "2026-11-19", "inspect_days_left": 4, "reasons": [], "uk_status": "нет запроса",
            "citizen_status": "нет ответа", "uk_due": null, "knm_date": knm_date
        }))
        .expect("состояние обращения")
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("дата")
    }

    /// Пока проверка не назначена, в шапке срок её организации; назначена — её дата.
    #[test]
    fn inspect_chip_follows_the_planned_inspection() {
        assert_eq!(inspect_chip(&state(None)), Some(InspectChip::Due(day(2026, 11, 19), 4)));
        assert_eq!(inspect_chip(&state(Some("2026-11-27"))), Some(InspectChip::Planned(day(2026, 11, 27))));
    }
}
