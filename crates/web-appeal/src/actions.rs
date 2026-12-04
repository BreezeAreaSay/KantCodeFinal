//! Окна коротких действий: ответ УК, проверка, приоритет, тип проблемы, передача, закрытие.
//! Окно одно, поля — по действию. В каждом одна главная кнопка и «Отмена».
use chrono::{Duration, NaiveDate};
use inspector_domain::letters::add_workdays;
use dto::{AppealDetail, CitizenStatus, EventType, NewEventBody, UkStatus};
use inspector_web_ui::prelude::*;
use serde_json::{Value, json};

use crate::model::{ActionKind, POINTS, use_card};

const OTHER: &str = "Другое";
/// Чем закончилось обращение: список для закрытия.
const RESULTS: [&str; 6] = [
    "Управляющая компания устранила нарушение, проверка не понадобилась",
    "Нарушение устранено после проверки",
    "Нарушение не подтвердилось",
    "Заявителю дан ответ, других мер не требуется",
    "Обращение передано в другое ведомство",
    OTHER,
];

impl ActionKind {
    fn title(self) -> &'static str {
        match self {
            ActionKind::UkAnswered => "Ответ управляющей компании",
            ActionKind::Knm => "Назначить проверку",
            ActionKind::Priority => "Изменить приоритет",
            ActionKind::Problem => "Исправить тип проблемы",
            ActionKind::Assign => "Передать обращение",
            ActionKind::Close => "Закрыть обращение",
        }
    }

    fn submit(self) -> &'static str {
        match self {
            ActionKind::UkAnswered => "Записать ответ",
            ActionKind::Knm => "Назначить проверку",
            ActionKind::Priority => "Изменить приоритет",
            ActionKind::Problem => "Сохранить тип проблемы",
            ActionKind::Assign => "Передать",
            ActionKind::Close => "Закрыть обращение",
        }
    }

    fn event(self) -> EventType {
        match self {
            ActionKind::UkAnswered => EventType::UkAnswered,
            ActionKind::Knm => EventType::KnmPlanned,
            ActionKind::Priority => EventType::PriorityAdjusted,
            ActionKind::Problem => EventType::ProblemChanged,
            ActionKind::Assign => EventType::Assigned,
            ActionKind::Close => EventType::Closed,
        }
    }
}

/// Готовое действие: что уйдёт в `payload` и что сказать после.
struct Built {
    payload: Value,
    done: String,
}

/// Два-три варианта в ряд: нажатый выделен.
#[component]
fn Segmented<T: Copy + PartialEq + Send + Sync + 'static>(
    #[prop(into)] label: String,
    value: RwSignal<T>,
    options: Vec<(T, &'static str)>,
) -> impl IntoView {
    view! {
        <div class="segmented" role="group" aria-label=label>
            {options.into_iter().map(|(option, text)| view! {
                <button type="button" aria-pressed=move || (value.get() == option).to_string() on:click=move |_| value.set(option)>{text}</button>
            }).collect_view()}
        </div>
    }
}

#[component]
fn Note(#[prop(into)] label: Signal<String>, #[prop(optional, into)] hint: String, value: RwSignal<String>) -> impl IntoView {
    view! {
        <label class="field">
            <span class="field__label">{move || label.get()}</span>
            <textarea class="textarea textarea--note" rows="3" prop:value=move || value.get() on:input=move |e| value.set(event_target_value(&e))></textarea>
            {(!hint.is_empty()).then(|| view! { <span class="field__hint">{hint}</span> })}
        </label>
    }
}

#[component]
pub(crate) fn ActionWindow() -> impl IntoView {
    let app = use_app();
    let card = use_card();
    let save = Mutation::new();
    let (open, kind) = (card.action_open, card.action);

    // поля всех действий; очищаются при каждом открытии
    let fixed = RwSignal::new(None::<bool>);
    let note = RwSignal::new(String::new());
    let date = RwSignal::new(String::new());
    let availability = RwSignal::new(None::<serde_json::Value>);
    let nearest = RwSignal::new(None::<NaiveDate>);
    let availability_error = RwSignal::new(None::<String>);
    let raise = RwSignal::new(true);
    let amount = RwSignal::new(20i32);
    let code = RwSignal::new(String::new());
    let inspector = RwSignal::new(String::new());
    let result = RwSignal::new(String::new());
    let confirmed = RwSignal::new(false);

    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        fixed.set(None);
        note.set(String::new());
        date.set(String::new());
        availability.set(None);
        nearest.set(None);
        availability_error.set(None);
        if kind.get_untracked() == ActionKind::Knm {
            let who = card.appeal.with_untracked(|a| a.as_ref().and_then(|a| a.assignee));
            if let (Some(who), Some(today)) = (who, app.today()) {
                let from = today + Duration::days(1);
                let to = today + Duration::days(731);
                leptos::task::spawn_local(async move {
                    let url = format!("/api/visits/free-days?inspector={who}&from={from}&to={to}");
                    match api::get::<serde_json::Value>(&url).await {
                        Ok(data) => {
                            let full = |d: NaiveDate| data["days"].as_array().is_some_and(|days| days.iter().any(|v| v["date"].as_str() == Some(&d.to_string()) && v["full"].as_bool() == Some(true)));
                            if let Some(first) = (0..731).scan(today, |day, _| { *day = add_workdays(*day, 1); Some(*day) }).take_while(|d| *d <= to).find(|d| !full(*d)) { nearest.set(Some(first)); date.set(first.to_string()); }
                            availability.set(Some(data));
                        }
                        Err(e) => availability_error.set(Some(e.message)),
                    }
                });
            } else { availability_error.set(Some("Сначала назначьте инспектора обращения".into())); }
        }
        raise.set(true);
        amount.set(20);
        code.set(String::new());
        inspector.set(String::new());
        confirmed.set(false);
        save.error.set(None);
        // УК сообщила, что всё устранено, — скорее всего этим и закончится
        let fixed_by_uk = card.appeal.with_untracked(|a| a.as_ref().and_then(|a| a.state.as_ref()).is_some_and(|s| s.uk_status == UkStatus::Fixed));
        result.set(if fixed_by_uk { RESULTS[0].to_string() } else { String::new() });
    });

    // Что отправить — или чего не хватает, чтобы отправить.
    let built = move || -> Result<Built, &'static str> {
        let text = note.with(|n| n.trim().to_string());
        let with_note = |mut payload: Value| {
            if !text.is_empty() {
                payload["note"] = json!(text);
            }
            payload
        };
        match kind.get() {
            ActionKind::UkAnswered => {
                let fixed = fixed.get().ok_or("Отметьте, устранено ли нарушение")?;
                Ok(Built { payload: json!({ "fixed": fixed, "note": text }), done: "Ответ УК записан".into() })
            }
            ActionKind::Knm => {
                let day = date.with(|d| d.parse::<NaiveDate>().ok()).ok_or("Укажите дату проверки")?;
                if app.today().is_some_and(|today| day <= today) { return Err("Дата проверки — не раньше завтрашнего дня"); }
                let Some(data) = availability.get() else { return Err("Дождитесь загрузки свободных дней"); };
                if data["days"].as_array().is_some_and(|days| days.iter().any(|v| v["date"].as_str() == Some(&day.to_string()) && v["full"].as_bool() == Some(true))) { return Err("На этот день уже назначено три выезда"); }
                Ok(Built { payload: with_note(json!({ "date": day })), done: format!("Проверка назначена на {}", format::date_words(day)) })
            }
            ActionKind::Priority => {
                if text.is_empty() {
                    return Err("Напишите причину");
                }
                let (up, by) = (raise.get(), amount.get());
                let done = format!("Приоритет {} на {by}", if up { "поднят" } else { "опущен" });
                Ok(Built { payload: json!({ "delta": if up { by } else { -by }, "note": text }), done })
            }
            ActionKind::Problem => {
                let new = code.get();
                if new.is_empty() {
                    return Err("Выберите тип проблемы");
                }
                if card.appeal.with(|a| a.as_ref().is_some_and(|a| a.problem.code == new)) {
                    return Err("Этот тип уже стоит у обращения");
                }
                Ok(Built { payload: json!({ "code": new }), done: "Тип проблемы исправлен".into() })
            }
            ActionKind::Assign => {
                let to = inspector.with(|i| i.parse::<dto::InspectorId>().ok()).ok_or("Выберите специалиста")?;
                Ok(Built { payload: with_note(json!({ "inspector": to })), done: format!("Обращение передано: {}", app.inspector_name(to)) })
            }
            ActionKind::Close => {
                let how = result.get();
                if how.is_empty() {
                    return Err("Выберите, чем закончилось обращение");
                }
                if how == OTHER && text.is_empty() {
                    return Err("Напишите, чем закончилось обращение");
                }
                if !confirmed.get() {
                    return Err("Подтвердите закрытие");
                }
                let payload = if how == OTHER { json!({ "result": text }) } else { with_note(json!({ "result": how })) };
                Ok(Built { payload, done: "Обращение закрыто".into() })
            }
        }
    };

    let submit = move |_| {
        let Ok(Built { payload, done }) = built() else { return };
        let Some(id) = card.appeal.with_untracked(|a| a.as_ref().map(|a| a.id)) else { return };
        let url = format!("/api/appeals/{id}/events");
        let event = NewEventBody { r#type: kind.get_untracked().event(), payload, author: Some(app.inspector.get_untracked()) };
        save.run(async move { api::post::<AppealDetail, _>(&url, &event).await }, move |detail| {
            card.applied(detail);
            save.toaster.show(done);
            open.set(false);
        });
    };

    let title = Signal::derive(move || kind.get().title().to_string());
    let footer = move || {
        view! {
            <span class="modal__note">{move || built().err()}</span>
            <button class="btn" on:click=move |_| open.set(false)>"Отмена"</button>
            <button class="btn btn--primary" disabled=move || built().is_err() || save.busy.get() on:click=submit>
                {move || if save.busy.get() { "Сохраняем…" } else { kind.get().submit() }}
            </button>
        }
    };

    view! {
        <Modal open=open title=title footer=footer>
            {move || match kind.get() {
                ActionKind::UkAnswered => view! {
                    <div class="field">
                        <span class="field__label">"Что ответила управляющая компания"</span>
                        <div>
                            <Segmented label="Что ответила управляющая компания" value=fixed
                                options=vec![(Some(true), "Нарушение устранено"), (Some(false), "Не устранено")]/>
                        </div>
                    </div>
                    <Note label="Примечание" hint="Например: что сделано, чем подтверждено — акт, фотографии" value=note/>
                }.into_any(),
                ActionKind::Knm => view! {
                    <label class="field">
                        <span class="field__label">"Дата проверки"</span>
                        <select class="select" prop:value=move || date.get() on:change=move |e| date.set(event_target_value(&e))>
                            <option value="">"Загрузка свободных дней…"</option>
                            {move || {
                                let Some(today) = app.today() else { return Vec::new() };
                                let Some(data) = availability.get() else { return Vec::new() };
                                (1..=731).map(|n| today + Duration::days(n)).map(|d| {
                                    let count = data["days"].as_array().and_then(|days| days.iter().find(|v| v["date"].as_str() == Some(&d.to_string()))).and_then(|v| v["count"].as_i64()).unwrap_or(0);
                                    view! { <option value=d.to_string() disabled={count >= 3}>{format!("{} — выездов: {}{}", d.format("%d.%m.%Y"), count, if count >= 3 { " (занят)" } else { "" })}</option> }
                                }).collect::<Vec<_>>()
                            }}
                        </select>
                        {move || availability_error.get().map(|e| view! { <span class="field__hint">{e}</span> })}
                        {move || {
                            let due = card.appeal.with(|a| a.as_ref().and_then(|a| a.state.as_ref()).map(|s| s.reply_due - Duration::days(5)));
                            (nearest.get().zip(due).is_some_and(|(d, due)| d > due)).then(|| view! { <span class="field__hint">"Свободного рабочего дня в сроке нет: предложен ближайший свободный день."</span> })
                        }}
                        <span class="field__hint">"Проверка появится в сроках и в выездах на этот день"</span>
                    </label>
                    <Note label="Примечание" value=note/>
                }.into_any(),
                ActionKind::Priority => {
                    let score = card.appeal.with_untracked(|a| a.as_ref().and_then(|a| a.state.as_ref()).map(|s| s.score));
                    view! {
                        <div class="field">
                            <span class="field__label">"Что сделать с обращением в очереди"</span>
                            <div class="hstack hstack--wrap">
                                <Segmented label="Поднять или опустить" value=raise options=vec![(true, "Поднять"), (false, "Опустить")]/>
                                <Segmented label="На сколько баллов" value=amount options=vec![(10, "на 10"), (20, "на 20")]/>
                            </div>
                            {score.map(|now| view! {
                                <span class="field__hint">{move || {
                                    let after = now + if raise.get() { amount.get() } else { -amount.get() };
                                    format!("Сейчас у обращения {}, станет {after}", format::count(i64::from(now), POINTS))
                                }}</span>
                            })}
                        </div>
                        <Note label="Причина" hint="Причина попадёт в журнал действий" value=note/>
                    }.into_any()
                }
                ActionKind::Problem => view! {
                    <label class="field">
                        <span class="field__label">"Тип проблемы"</span>
                        <select class="select" prop:value=move || code.get() on:change=move |e| code.set(event_target_value(&e))>
                            <option value="">"Выберите тип"</option>
                            {move || {
                                let current = card.appeal.with(|a| a.as_ref().map(|a| a.problem.code.clone())).unwrap_or_default();
                                app.meta.data.with(|m| m.as_ref().map(|m| m.problem_types.iter().map(|t| {
                                    let severity = m.severity_labels.get(&t.severity).map(|s| format!(" — {s}")).unwrap_or_default();
                                    let mark = if t.code == current { " (сейчас)" } else { "" };
                                    view! { <option value=t.code.clone()>{format!("{}{severity}{mark}", t.label)}</option> }
                                }).collect_view()))
                            }}
                        </select>
                        <span class="field__hint">"Приоритет пересчитается. Модель этот тип больше не изменит."</span>
                    </label>
                }.into_any(),
                ActionKind::Assign => {
                    let current = card.appeal.with_untracked(|a| a.as_ref().and_then(|a| a.assignee));
                    view! {
                        <label class="field">
                            <span class="field__label">"Кому передать"</span>
                            <select class="select" prop:value=move || inspector.get() on:change=move |e| inspector.set(event_target_value(&e))>
                                <option value="">"Выберите специалиста"</option>
                                {move || app.meta.data.with(|m| m.as_ref().map(|m| m.inspectors.iter().filter(|i| Some(i.id) != current).map(|i| {
                                    view! { <option value=i.id.to_string()>{i.name.clone()}</option> }
                                }).collect_view()))}
                            </select>
                            <span class="field__hint">{move || match current {
                                Some(id) => format!("Сейчас обращение ведёт {}", app.inspector_name(id)),
                                None => "Сейчас обращение никто не ведёт".to_string(),
                            }}</span>
                        </label>
                        <Note label="Примечание" value=note/>
                    }.into_any()
                }
                ActionKind::Close => {
                    let no_final = card.appeal.with_untracked(|a| {
                        a.as_ref().and_then(|a| a.state.as_ref()).is_some_and(|s| s.citizen_status != CitizenStatus::Final)
                    });
                    view! {
                        <label class="field">
                            <span class="field__label">"Чем закончилось"</span>
                            // выбранное задаём на пунктах: список может открыться уже с подсказанным итогом
                            <select class="select" on:change=move |e| result.set(event_target_value(&e))>
                                <option value="" selected=move || result.with(String::is_empty)>"Выберите итог"</option>
                                {RESULTS.into_iter().map(|r| view! { <option value=r selected=move || result.with(|now| now == r)>{r}</option> }).collect_view()}
                            </select>
                        </label>
                        <Note label=Signal::derive(move || if result.with(|r| r == OTHER) { "Чем закончилось обращение" } else { "Примечание" }.to_string()) value=note/>
                        {no_final.then(|| view! {
                            <div class="note"><Icon name="triangle-alert"/><div>"Итоговый ответ заявителю по этому обращению ещё не отмечен."</div></div>
                        })}
                        <label class="check">
                            <input type="checkbox" prop:checked=move || confirmed.get() on:change=move |e| confirmed.set(event_target_checked(&e))/>
                            <span>"Подтверждаю: работа завершена, обращение уйдёт из очереди."</span>
                        </label>
                    }.into_any()
                }
            }}
            {move || save.error.get().map(|e| view! { <ErrorBox message=format!("Не удалось сохранить: {e}")/> })}
        </Modal>
    }
}
