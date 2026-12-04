//! Окно «Новое обращение»: текст и адрес, после добавления — что получилось и где оно в очереди.
use crate::text::personal_data_words;
use dto::{AppealDetail, AppealId, HouseSearchItem, HouseSearchQuery, InspectorId, NewAppealBody, QueueFilters, QueueResponse};
use gloo_timers::future::TimeoutFuture;
use inspector_web_ui::prelude::*;
use leptos::task::spawn_local;
use leptos::{ev, html};
use leptos_router::hooks::use_navigate;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

/// С какой длины строки ищем дом и сколько ждём после последней нажатой клавиши.
const MIN_CHARS: usize = 3;
const DELAY_MS: u32 = 250;
/// Сколько подсказок просим у сервера.
const SUGGESTIONS: u32 = 8;
/// Больше строк очереди за один запрос сервер не отдаёт.
const QUEUE_MAX: u32 = 200;

/// Набранное в форме. Живёт снаружи окна: случайно закрытое окно открывается с тем же текстом.
#[derive(Clone, Copy)]
struct Draft {
    text: RwSignal<String>,
    address: RwSignal<String>,
    /// Дом, выбранный из подсказок; `None` — адрес введён вручную.
    house: RwSignal<Option<HouseSearchItem>>,
}

/// Место нового обращения в очереди того, кому оно назначено.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    at: Option<i64>,
    total: i64,
}

async fn place_in_queue(id: AppealId, assignee: Option<InspectorId>) -> Result<Place, ApiError> {
    let mut offset = 0u32;
    loop {
        let filters = QueueFilters { assignee, limit: Some(QUEUE_MAX), offset: Some(offset), ..Default::default() };
        let part = api::get_with::<QueueResponse, _>("/api/queue", &filters).await?;
        if let Some(i) = part.items.iter().position(|it| it.id == id) {
            return Ok(Place { at: Some(i64::from(offset) + i as i64 + 1), total: part.total });
        }
        offset += part.items.len() as u32;
        if part.items.is_empty() || i64::from(offset) >= part.total {
            return Ok(Place { at: None, total: part.total });
        }
    }
}

/// Прокрутка любого элемента страницы: событие не всплывает, поэтому ловим его на погружении у окна.
fn on_any_scroll(cb: impl Fn() + 'static) {
    let closure = Closure::<dyn Fn()>::new(cb);
    let _ = window().add_event_listener_with_callback_and_bool("scroll", closure.as_ref().unchecked_ref(), true);
    let held = StoredValue::new_local(Some(closure));
    on_cleanup(move || {
        held.try_update_value(|c| {
            if let Some(c) = c.take() {
                let _ = window().remove_event_listener_with_callback_and_bool("scroll", c.as_ref().unchecked_ref(), true);
            }
        });
    });
}

/// Где показать подсказки: под полем, а если места там мало — над ним. Список лежит поверх окна и им не обрезается.
fn place_style(input: &web_sys::HtmlInputElement) -> String {
    let rect = input.get_bounding_client_rect();
    let screen = window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
    let (below, above) = (screen - rect.bottom() - 12.0, rect.top() - 12.0);
    let side = format!("left:{:.0}px;width:{:.0}px", rect.left(), rect.width());
    if below >= 180.0 || below >= above {
        format!("{side};top:{:.0}px;max-height:{:.0}px", rect.bottom() + 4.0, below.clamp(120.0, 340.0))
    } else {
        format!("{side};bottom:{:.0}px;max-height:{:.0}px", screen - rect.top() + 4.0, above.clamp(120.0, 340.0))
    }
}

/// Поле адреса с подсказками домов из реестра. Выбор подсказки запоминает дом; адрес можно ввести и без выбора.
#[component]
fn AddressField(draft: Draft, #[prop(into)] disabled: Signal<bool>) -> impl IntoView {
    let input = NodeRef::<html::Input>::new();
    let list_open = RwSignal::new(false);
    let active = RwSignal::new(None::<usize>);
    let place = RwSignal::new(String::new());
    let typed = Memo::new(move |_| draft.address.with(|a| a.trim().to_string()));

    // запрос уходит, когда печатать перестали
    let settled = RwSignal::new(String::new());
    let seq = StoredValue::new(0u32);
    Effect::new(move |_| {
        let q = typed.get();
        let id = seq.get_value().wrapping_add(1);
        seq.set_value(id);
        spawn_local(async move {
            TimeoutFuture::new(DELAY_MS).await;
            if seq.try_get_value() == Some(id) {
                settled.try_set(q);
            }
        });
    });
    let found = use_query(
        move || (settled.get(), draft.house.with(Option::is_some)),
        |(q, chosen)| async move {
            if chosen || q.chars().count() < MIN_CHARS {
                return Ok(Vec::new());
            }
            api::get_with::<Vec<HouseSearchItem>, _>("/api/houses", &HouseSearchQuery { search: q, limit: Some(SUGGESTIONS) }).await
        },
    );
    // ответ относится к тому, что набрано сейчас
    let answered = move || {
        draft.house.with(Option::is_none) && typed.with(|t| t.chars().count() >= MIN_CHARS) && settled.get() == typed.get() && !found.loading.get()
    };
    let options = Memo::new(move |_| if list_open.get() && !disabled.get() && answered() { found.data.get().unwrap_or_default() } else { Vec::new() });

    let update_place = move || {
        if let Some(el) = input.get_untracked() {
            place.try_set(place_style(&el));
        }
    };
    Effect::new(move |_| {
        if !options.with(Vec::is_empty) {
            update_place();
        }
    });
    let resized = window_event_listener(ev::resize, move |_| update_place());
    on_cleanup(move || resized.remove());
    on_any_scroll(update_place);

    let choose = move |item: HouseSearchItem| {
        draft.address.set(item.address.clone());
        draft.house.set(Some(item));
        list_open.set(false);
        active.set(None);
    };
    let on_key = move |e: ev::KeyboardEvent| {
        let n = options.with_untracked(Vec::len);
        match e.key().as_str() {
            "ArrowDown" | "ArrowUp" if n > 0 => {
                e.prevent_default();
                let down = e.key() == "ArrowDown";
                active.update(|a| {
                    *a = Some(match *a {
                        None if down => 0,
                        None => n - 1,
                        Some(i) if down => (i + 1) % n,
                        Some(i) => (i + n - 1) % n,
                    })
                });
            }
            "ArrowDown" | "ArrowUp" => list_open.set(true),
            "Enter" => {
                if let Some(item) = active.get_untracked().and_then(|i| options.with_untracked(|o| o.get(i).cloned())) {
                    e.prevent_default();
                    choose(item);
                }
            }
            // первое нажатие Esc убирает подсказки, а не закрывает окно с набранным текстом
            "Escape" if n > 0 => {
                e.prevent_default();
                e.stop_propagation();
                list_open.set(false);
            }
            _ => {}
        }
    };
    let hint = move || {
        if let Some(uk) = draft.house.with(|h| h.as_ref().map(|h| h.uk_name.clone())) {
            return match uk {
                Some(name) => format!("Дом из реестра, управляет {}.", format::company_short(&name)),
                None => "Дом из реестра. Управляющая компания у него не найдена.".to_string(),
            };
        }
        if list_open.get() && answered() && found.error.get().is_some() {
            return "Подсказки не загрузились. Адрес можно ввести и так.".to_string();
        }
        if list_open.get() && answered() && found.data.with(|d| d.as_ref().is_some_and(Vec::is_empty)) {
            return "В реестре такого адреса нет. Обращение можно добавить и так: адрес сохранится, как введён.".to_string();
        }
        "Начните вводить улицу и номер дома: появятся дома из реестра. Адрес можно ввести и без выбора.".to_string()
    };

    view! {
        <div class="field">
            <label class="field__label" for="new-appeal-address">"Адрес дома"</label>
            <input class="input" id="new-appeal-address" type="text" node_ref=input autocomplete="off" placeholder="Улица и номер дома"
                role="combobox" aria-autocomplete="list" aria-controls="new-appeal-houses"
                aria-expanded=move || (!options.with(Vec::is_empty)).to_string()
                aria-activedescendant=move || active.get().filter(|i| *i < options.with(Vec::len)).map(|i| format!("new-appeal-house-{i}"))
                prop:value=move || draft.address.get()
                disabled=move || disabled.get()
                on:input=move |e| {
                    draft.address.set(event_target_value(&e));
                    draft.house.set(None);
                    list_open.set(true);
                    active.set(None);
                }
                on:keydown=on_key
                on:blur=move |_| list_open.set(false)/>
            <Show when=move || !options.with(Vec::is_empty)>
                // нажатие мыши не уводит курсор из поля: иначе список закрылся бы раньше, чем сработает выбор
                <ul class="menu suggest" id="new-appeal-houses" role="listbox" aria-label="Дома из реестра" style=move || place.get()
                    on:mousedown=move |e| e.prevent_default()>
                    {move || options.get().into_iter().enumerate().map(|(i, item)| {
                        let note = match (&item.uk_name, item.municipality == "27701000") {
                            (Some(uk), true) => format::company_short(uk),
                            (Some(uk), false) => format!("{} · {}", item.territory.clone().unwrap_or_default().replace('"', ""), format::company_short(uk)),
                            (None, true) => "управляющая компания не найдена".to_string(),
                            (None, false) => item.territory.clone().unwrap_or_default().replace('"', ""),
                        };
                        let address = item.address.clone();
                        view! {
                            <li class="menu__item suggest__item" id=format!("new-appeal-house-{i}") role="option"
                                aria-selected=move || (active.get() == Some(i)).to_string()
                                on:click=move |_| choose(item.clone())>
                                <span>{address}</span><small>{note}</small>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            </Show>
            <span class="field__hint">{hint}</span>
        </div>
    }
}

/// Форма: текст обращения и адрес.
#[component]
fn Form(draft: Draft, save: Mutation, #[prop(into)] on_submit: Callback<()>) -> impl IntoView {
    let area = NodeRef::<html::Textarea>::new();
    // окно открылось на форме — курсор сразу в поле текста
    Effect::new(move |_| {
        if let Some(t) = area.get() {
            request_animation_frame(move || {
                let _ = t.focus();
            });
        }
    });
    let busy = Signal::derive(move || save.busy.get());
    view! {
        <Field label="Текст обращения" hint="Как написал или продиктовал заявитель. Телефоны и фамилии убирать не нужно: в письмо управляющей компании они не попадут.">
            <textarea class="textarea" rows="7" required node_ref=area
                prop:value=move || draft.text.get()
                disabled=move || busy.get()
                on:input=move |e| draft.text.set(event_target_value(&e))
                on:keydown=move |e| {
                    if e.key() == "Enter" && (e.ctrl_key() || e.meta_key()) {
                        e.prevent_default();
                        on_submit.run(());
                    }
                }></textarea>
        </Field>
        <AddressField draft=draft disabled=busy/>
        {move || save.error.get().map(|e| view! { <ErrorBox message=format!("Обращение не добавлено. {e} Текст и адрес на месте: можно попробовать ещё раз.")/> })}
    }
}

/// Итог: что за проблема, насколько тяжёлая, какое место в очереди и что найдено в тексте.
#[component]
fn Added(appeal: AppealDetail) -> impl IntoView {
    let app = use_app();
    let (id, assignee) = (appeal.id, appeal.assignee);
    let place = use_query(move || (id, assignee), |(id, assignee)| place_in_queue(id, assignee));
    let severity = appeal.state.as_ref().map(|s| s.severity).unwrap_or(appeal.problem.severity);
    let severity_label = appeal.state.as_ref().map(|s| s.severity_label.clone()).unwrap_or_else(|| app.severity_label(severity));
    let found = appeal.personal_data_found.as_ref().and_then(personal_data_words);
    let whose = move || match assignee {
        Some(a) if a == app.inspector.get() => "Место в вашей очереди".to_string(),
        Some(a) => format!("Место в очереди — {}", app.inspector_name(a)),
        None => "Место в очереди отдела".to_string(),
    };
    view! {
        <div class="vstack">
            <div class="card__title">{appeal.problem.label}</div>
            <div class="hstack hstack--wrap">
                <SeverityChip severity=severity.get() label=severity_label/>
                {appeal.address.map(|a| view! { <span class="secondary">{format::address_short(&a)}</span> })}
            </div>
            <dl class="kv">
                <dt>{whose}</dt>
                <dd class="num">{move || match (place.data.get(), place.error.get()) {
                    (Some(Place { at: Some(at), total }), _) => format!("{} из {}", format::number(at), format::number(total)),
                    (Some(_), _) => "ещё у администратора: в очередь попадёт после передачи".to_string(),
                    (None, Some(_)) => "посчитать не удалось".to_string(),
                    _ => "считаем…".to_string(),
                }}</dd>
            </dl>
            {found.map(|words| view! {
                <div class="note note--info">
                    <Icon name="info"/>
                    <div>{format!("В тексте есть персональные данные: {words}. В письмо управляющей компании они не попадут.")}</div>
                </div>
            })}
        </div>
    }
}

/// Окно «Новое обращение». Открывается сигналом `app.new_appeal_open`.
#[component]
pub(crate) fn NewAppealModal() -> impl IntoView {
    let app = use_app();
    let open = app.new_appeal_open;
    let draft = Draft { text: RwSignal::new(String::new()), address: RwSignal::new(String::new()), house: RwSignal::new(None) };
    let added = RwSignal::new(None::<AppealDetail>);
    let save = Mutation::new();
    let navigate = StoredValue::new_local(use_navigate());

    // окно закрыли на итоге или на ошибке — в следующий раз оно откроется формой; набранный текст остаётся
    Effect::new(move |_| {
        if !open.get() {
            if added.with_untracked(Option::is_some) {
                added.set(None);
            }
            if save.error.with_untracked(Option::is_some) {
                save.error.set(None);
            }
        }
    });

    let submit = move || {
        let text = draft.text.get_untracked().trim().to_string();
        if text.is_empty() || save.busy.get_untracked() {
            return;
        }
        let typed = draft.address.get_untracked().trim().to_string();
        let house = draft.house.get_untracked();
        let body = NewAppealBody {
            text,
            address: match &house {
                Some(h) => Some(h.address.clone()),
                None => (!typed.is_empty()).then_some(typed),
            },
            house_id: house.as_ref().map(|h| h.id),
            municipality: house.map(|h| h.municipality),
            assignee: Some(app.inspector.get_untracked()),
            ..Default::default()
        };
        save.run(async move { api::post::<AppealDetail, _>("/api/appeals", &body).await }, move |appeal| {
            draft.text.try_set(String::new());
            draft.address.try_set(String::new());
            draft.house.try_set(None);
            added.try_set(Some(appeal));
        });
    };
    let open_added = move || {
        if let Some(id) = added.with_untracked(|a| a.as_ref().map(|a| a.id)) {
            navigate.with_value(|go| go(&routes::appeal(id), Default::default()));
            open.set(false);
        }
    };
    let title = Signal::derive(move || match added.with(|a| a.as_ref().map(|a| a.id)) {
        Some(id) => format!("Обращение № {id} добавлено в очередь"),
        None => "Новое обращение".to_string(),
    });

    view! {
        <Modal open=open title=title footer=move || view! {
            {move || if added.with(Option::is_some) {
                view! {
                    <button class="btn" on:click=move |_| added.set(None)>"Добавить ещё одно"</button>
                    <button class="btn btn--primary" on:click=move |_| open_added()>"Открыть обращение"</button>
                }.into_any()
            } else {
                view! {
                    <button class="btn" on:click=move |_| open.set(false)>"Отмена"</button>
                    <button class="btn btn--primary" disabled=move || save.busy.get() || draft.text.with(|t| t.trim().is_empty()) on:click=move |_| submit()>
                        {move || if save.busy.get() { "Добавляем…" } else { "Добавить в очередь" }}
                    </button>
                }.into_any()
            }}
        }>
            {move || match added.get() {
                Some(appeal) => view! { <Added appeal=appeal/> }.into_any(),
                None => view! { <Form draft=draft save=save on_submit=move |_| submit()/> }.into_any(),
            }}
        </Modal>
    }
}
