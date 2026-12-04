//! Окно письма: одно на запрос в УК, информационное письмо и ответ заявителю.
//! Письмо готовит сервер; инспектор читает, правит, отправляет из своей почты и отмечает здесь отправленным.
use std::time::Duration;

use dto::{
    AppealDetail, ChainStatus, CitizenAnswerKind, CompanyBrief, CompanySearchQuery, Draft, DraftBody, DraftKind, EventType, NewEventBody, UkStatus,
};
use inspector_domain::anonymize::leaks;
use inspector_web_ui::prelude::*;
use leptos::html;
use leptos::task::spawn_local;
use serde_json::json;

use crate::model::{company_title, last_event, use_card};

/// Какой ответ предложить, если его не подсказали: о том, что по обращению уже сделано.
fn default_citizen_kind(a: &AppealDetail) -> CitizenAnswerKind {
    if let Some(kind) = chain_kind(a) {
        return kind;
    }
    if a.state.as_ref().is_some_and(|s| s.knm_date.is_some()) {
        return CitizenAnswerKind::KnmPlanned;
    }
    if a.events.iter().any(|e| matches!(e.r#type, EventType::UkRequestSent | EventType::UkLetterSent)) {
        return CitizenAnswerKind::UkLetterSent;
    }
    a.hints.iter().find_map(|h| h.suggest.as_ref()?.citizen_kind).unwrap_or(CitizenAnswerKind::UkLetterSent)
}

/// Ответ по цепочке «КНМ → предписание → проверка»: о чём заявителю пора сообщить. `None` — цепочки нет.
fn chain_kind(a: &AppealDetail) -> Option<CitizenAnswerKind> {
    match a.state.as_ref()?.chain {
        ChainStatus::NoViolation => Some(CitizenAnswerKind::KnmNoViolation),
        ChainStatus::Fixed => Some(CitizenAnswerKind::PrescriptionDone),
        ChainStatus::NotFixed => Some(CitizenAnswerKind::PrescriptionNotDone),
        ChainStatus::Active => {
            // новое предписание после «не исполнено» — отдельный ответ: прежнее не исполнено, выдано новое
            let failed_before = a
                .events
                .iter()
                .rev()
                .take_while(|e| e.r#type != EventType::KnmDone)
                .any(|e| e.r#type == EventType::PrescriptionChecked && e.payload.get("fixed").and_then(|v| v.as_bool()) == Some(false));
            Some(if failed_before { CitizenAnswerKind::PrescriptionNotDone } else { CitizenAnswerKind::PrescriptionIssued })
        }
        ChainStatus::NeedPrescription | ChainStatus::NoChain => None,
    }
}

/// Итоговый ли ответ: после него обращение можно закрывать. Сообщение об итоге проверки без нарушения и об
/// исполнении предписания — итоговое; о выданном предписании — нет, дальше проверка исполнения.
fn is_final_by_default(kind: CitizenAnswerKind) -> bool {
    matches!(kind, CitizenAnswerKind::KnmNoViolation | CitizenAnswerKind::PrescriptionDone)
}

/// Выбранный вид ответа расходится с тем, что сделано по обращению и по дому.
fn citizen_kind_warning(a: &AppealDetail, kind: CitizenAnswerKind) -> Option<&'static str> {
    match kind {
        CitizenAnswerKind::KnmPlanned => {
            let own = a.state.as_ref().is_some_and(|s| s.knm_date.is_some());
            let house = a.related_open.iter().any(|r| r.knm_date.is_some());
            (!own && !house).then_some("Проверка ещё не назначена, поэтому даты в ответе нет. Сначала назначьте проверку.")
        }
        CitizenAnswerKind::PrescriptionActive => a
            .house
            .as_ref()
            .is_none_or(|h| h.active_prescriptions.is_empty())
            .then_some("Действующих предписаний по дому нет: проверьте, подходит ли такой ответ."),
        CitizenAnswerKind::KnmNoViolation => (!a.events.iter().any(|e| e.r#type == EventType::KnmDone && e.payload.get("violation").and_then(|v| v.as_bool()) == Some(false)))
            .then_some("По обращению нет отмеченного итога проверки «нарушений нет». Сначала отметьте итог."),
        CitizenAnswerKind::PrescriptionIssued => {
            (!a.events.iter().any(|e| e.r#type == EventType::PrescriptionIssued)).then_some("Предписание ещё не выдано, поэтому срока в ответе нет. Сначала выдайте предписание.")
        }
        CitizenAnswerKind::PrescriptionDone => (!a.events.iter().any(|e| e.r#type == EventType::PrescriptionChecked && e.payload.get("fixed").and_then(|v| v.as_bool()) == Some(true)))
            .then_some("Исполнение предписания ещё не отмечено. Сначала отметьте итог проверки исполнения."),
        CitizenAnswerKind::PrescriptionNotDone => {
            let failed = a.events.iter().any(|e| e.r#type == EventType::PrescriptionChecked && e.payload.get("fixed").and_then(|v| v.as_bool()) == Some(false));
            let renewed = a.state.as_ref().is_some_and(|s| s.chain == ChainStatus::Active) && chain_kind(a) == Some(CitizenAnswerKind::PrescriptionNotDone);
            if !failed { Some("Предписание не отмечено как не исполненное: сначала отметьте итог проверки исполнения.") } else if !renewed { Some("Новое предписание ещё не выдано, поэтому срока в ответе нет. Сначала выдайте его.") } else { None }
        }
        CitizenAnswerKind::UkLetterSent => {
            let own = a.events.iter().any(|e| matches!(e.r#type, EventType::UkRequestSent | EventType::UkLetterSent));
            // запрос по такой же проблеме мог уйти по соседнему обращению этого дома
            let house = a.related_open.iter().any(|r| r.same_problem && matches!(r.uk_status, UkStatus::Waiting | UkStatus::Overdue));
            (!own && !house).then_some("Письмо в управляющую компанию по этому обращению ещё не отмечено отправленным.")
        }
    }
}

/// Повторный запрос возможен, но о первом нужно напомнить: новый сдвинет срок ответа.
fn repeat_warning(a: &AppealDetail) -> Option<String> {
    let sent = last_event(a, EventType::UkRequestSent)?;
    let due = sent.due_date.map(|d| format!(", ответ ждём до {}", format::date_words(d))).unwrap_or_default();
    Some(format!(
        "Запрос по этому обращению уже отмечен отправленным {}{due}. Новый запрос сдвинет срок ответа.",
        format::date_words(sent.date)
    ))
}

/// Буфер обмена есть не везде (например, сайт открыт не по https). Без него — `false`, и текст выделяется в поле.
async fn copy(text: &str) -> bool {
    let has_clipboard = js_sys::Reflect::get(&window().navigator(), &"clipboard".into()).is_ok_and(|c| c.is_object());
    has_clipboard && copy_to_clipboard(text).await
}

/// Поле письма растёт по тексту, чтобы письмо читалось целиком, а прокрутка в окне была одна.
fn fit_height(field: &web_sys::HtmlTextAreaElement) {
    let scroller = field.closest(".modal__body").ok().flatten();
    let top = scroller.as_ref().map(|s| s.scroll_top());
    let style = web_sys::HtmlElement::style(field);
    let _ = style.set_property("height", "auto");
    let height = field.scroll_height();
    if height > 0 {
        let _ = style.set_property("height", &format!("{}px", height + 2));
    }
    if let (Some(s), Some(top)) = (scroller, top) {
        s.set_scroll_top(top);
    }
}

#[component]
pub(crate) fn LetterWindow() -> impl IntoView {
    let app = use_app();
    let card = use_card();
    let save = Mutation::new();
    let open = card.letter_open;

    // состояние окна: заполняется заново при каждом открытии
    let citizen_kind = RwSignal::new(CitizenAnswerKind::UkLetterSent);
    let company = RwSignal::new(None::<CompanyBrief>);
    let picking = RwSignal::new(false);
    let draft = RwSignal::new(None::<Draft>);
    let draft_error = RwSignal::new(None::<String>);
    let body = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let edited = RwSignal::new(false);
    let is_final = RwSignal::new(false);
    // что сказать в подвале после копирования: `Ok` — текст в буфере, `Err` — буфер недоступен
    let copied = RwSignal::new(None::<Result<&'static str, &'static str>>);
    let request_no = StoredValue::new(0u32);
    let field = NodeRef::<html::Textarea>::new();

    let kind = move || card.letter.get().kind;
    let to_citizen = move || kind() == DraftKind::CitizenAnswer;

    // Черновик запрашивается при открытии и заново — при смене вида ответа или компании.
    let load = move || {
        let Some(a) = card.appeal.get_untracked() else { return };
        let request = card.letter.get_untracked();
        let citizen = request.kind == DraftKind::CitizenAnswer;
        let query = DraftBody {
            kind: request.kind,
            citizen_kind: citizen.then(|| citizen_kind.get_untracked()),
            uk_inn: if citizen { None } else { company.with_untracked(|c| c.as_ref().map(|c| c.inn.clone())) },
        };
        let no = request_no.get_value().wrapping_add(1);
        request_no.set_value(no);
        draft.set(None);
        draft_error.set(None);
        copied.set(None);
        let url = format!("/api/appeals/{}/draft", a.id);
        spawn_local(async move {
            let answer = api::post::<Draft, _>(&url, &query).await;
            // ответ устарел: уже просили другой черновик или окно закрыто
            if request_no.try_get_value() != Some(no) {
                return;
            }
            match answer {
                Ok(d) => {
                    body.try_set(d.body().to_string());
                    if let Draft::Letter(letter) = &d {
                        email.try_set(letter.to_email.clone());
                    }
                    edited.try_set(false);
                    draft.try_set(Some(d));
                }
                Err(e) => {
                    draft_error.try_set(Some(e.message));
                }
            }
        });
    };

    Effect::new(move |_| {
        if !open.get() {
            request_no.update_value(|n| *n = n.wrapping_add(1));
            return;
        }
        let Some(a) = card.appeal.get_untracked() else { return };
        let request = card.letter.get_untracked();
        let kind = request.citizen_kind.unwrap_or_else(|| default_citizen_kind(&a));
        citizen_kind.set(kind);
        company.set(None);
        picking.set(request.pick_company);
        is_final.set(is_final_by_default(kind));
        save.error.set(None);
        load();
    });

    Effect::new(move |_| {
        body.track();
        if let Some(f) = field.get() {
            fit_height(&f);
        }
    });

    let letter = move || draft.with(|d| match d {
        Some(Draft::Letter(l)) => Some(l.clone()),
        _ => None,
    });
    let to_name = move || letter().map(|l| l.to_name.trim().to_string()).unwrap_or_default();
    let ready = move || draft.with(Option::is_some) && !body.with(|b| b.trim().is_empty());
    // чего не хватает, чтобы отметить письмо отправленным
    let missing = move || {
        if draft.with(Option::is_none) {
            return None;
        }
        if !to_citizen() && to_name().is_empty() {
            return Some("Сначала выберите управляющую компанию");
        }
        body.with(|b| b.trim().is_empty()).then_some("Письмо пустое")
    };
    let can_send = move || draft.with(Option::is_some) && missing().is_none() && !save.busy.get();
    // в почту — только когда есть и текст, и получатель
    let can_mail = move || ready() && missing().is_none();

    // Пока текст не трогали — проверка сервера; после правки проверяем здесь тем же кодом, что на сервере.
    let findings = move || -> Vec<String> {
        if edited.get() {
            let allow_apartment = kind() == DraftKind::UkRequest && card.appeal.with(|a| a.as_ref().is_some_and(|a| a.problem.apartment));
            body.with(|b| leaks(b, allow_apartment)).into_iter().map(String::from).collect()
        } else {
            letter().map(|l| l.check).unwrap_or_default()
        }
    };

    let copy_text = move |message: &'static str| {
        let text = body.get_untracked();
        spawn_local(async move {
            if copy(&text).await {
                copied.try_set(Some(Ok(message)));
            } else {
                if let Some(f) = field.get_untracked() {
                    let _ = f.focus();
                    f.select();
                }
                copied.try_set(Some(Err("Буфер обмена недоступен. Текст выделен: нажмите Ctrl+C")));
            }
        });
    };

    let send = move |_| {
        if !can_send() {
            return;
        }
        let Some(a) = card.appeal.get_untracked() else { return };
        let text = body.get_untracked().trim().to_string();
        let author = app.inspector.get_untracked();
        let (event, payload, done) = match kind() {
            DraftKind::CitizenAnswer => {
                let last = is_final.get_untracked();
                let done = if last { "Итоговый ответ заявителю отмечен отправленным" } else { "Промежуточный ответ заявителю отмечен отправленным" };
                (EventType::CitizenAnswered, json!({ "final": last, "kind": citizen_kind.get_untracked(), "body": text }), done)
            }
            letter_kind => {
                let mut payload = json!({ "body": text, "to_email": email.get_untracked().trim(), "to_name": to_name() });
                if let Some(c) = company.get_untracked() {
                    payload["uk_inn"] = json!(c.inn);
                }
                if letter_kind == DraftKind::UkRequest {
                    (EventType::UkRequestSent, payload, "Запрос отмечен отправленным")
                } else {
                    (EventType::UkLetterSent, payload, "Информационное письмо отмечено отправленным")
                }
            }
        };
        let url = format!("/api/appeals/{}/events", a.id);
        let event = NewEventBody { r#type: event, payload, author: Some(author) };
        save.run(async move { api::post::<AppealDetail, _>(&url, &event).await }, move |detail| {
            card.applied(detail);
            save.toaster.show(done);
            open.set(false);
        });
    };

    // текст письма в адрес не кладём: у кириллицы он не влезает в ограничения почтовых программ
    let mailto = move || {
        let subject = letter().map(|l| l.subject).unwrap_or_default();
        format!(
            "mailto:{}?subject={}",
            String::from(js_sys::encode_uri(email.get().trim())),
            String::from(js_sys::encode_uri_component(&subject))
        )
    };

    let title = Signal::derive(move || {
        match kind() {
            DraftKind::UkRequest => "Запрос в управляющую компанию",
            DraftKind::InfoLetter => "Информационное письмо в управляющую компанию",
            DraftKind::CitizenAnswer => "Ответ заявителю",
        }
        .to_string()
    });

    let footer = move || {
        view! {
            <span class="modal__note" aria-live="polite">
                {move || match (missing(), copied.get()) {
                    (Some(text), _) => text.into_any(),
                    (None, Some(Ok(text))) => view! { <span class="checkline"><Icon name="check"/>{text}</span> }.into_any(),
                    (None, Some(Err(text))) => text.into_any(),
                    (None, None) if to_citizen() => "Ответ уходит заявителю не отсюда: здесь только отметка об отправке".into_any(),
                    (None, None) => "Письмо уходит из вашей почты: здесь только отметка об отправке".into_any(),
                }}
            </span>
            <Show when=move || !to_citizen()>
                <a class="btn" href=mailto aria-disabled=move || (!can_mail()).to_string() on:click=move |e| {
                    if can_mail() {
                        copy_text("Текст письма скопирован — вставьте его в письмо");
                    } else {
                        e.prevent_default();
                    }
                }>
                    <Icon name="mail"/>"Открыть в почте"
                </a>
            </Show>
            <button class="btn" disabled=move || !ready() on:click=move |_| copy_text("Текст письма скопирован")>
                <Icon name="copy"/>"Скопировать текст"
            </button>
            <button class="btn btn--primary" disabled=move || !can_send() on:click=send>
                {move || if save.busy.get() { "Сохраняем…" } else { "Отметить отправленным" }}
            </button>
        }
    };

    view! {
        <Modal open=open title=title wide=true footer=footer>
            // вид ответа заявителю: смена перезапрашивает черновик
            {move || to_citizen().then(|| view! {
                <fieldset class="kinds">
                    <legend class="field__label">"О чём сообщаем заявителю"</legend>
                    {move || {
                        let labels = app.meta.data.with(|m| m.as_ref().map(|m| m.citizen_answer_kinds.clone()).unwrap_or_default());
                        let demo = card.appeal.with(|a| a.as_ref().and_then(|a| a.house.as_ref()).is_some_and(|h| h.active_prescriptions.iter().any(|p| p.is_demo)));
                        CitizenAnswerKind::ALL.iter().map(|&k| {
                            let label = labels.get(&k).cloned().unwrap_or_else(|| k.as_str().to_string());
                            let demo = (k == CitizenAnswerKind::PrescriptionActive && demo).then(|| view! { " "<DemoTag/> });
                            view! {
                                <label class="check">
                                    <input type="radio" name="citizen-kind" prop:checked=move || citizen_kind.get() == k
                                        on:change=move |_| { citizen_kind.set(k); is_final.set(is_final_by_default(k)); load(); }/>
                                    <span>{label}{demo}</span>
                                </label>
                            }
                        }).collect_view()
                    }}
                </fieldset>
            })}
            {move || {
                let a = card.appeal.get()?;
                let warning = match kind() {
                    DraftKind::CitizenAnswer => citizen_kind_warning(&a, citizen_kind.get()).map(String::from),
                    DraftKind::UkRequest => repeat_warning(&a),
                    DraftKind::InfoLetter => None,
                };
                warning.map(|text| view! { <div class="note"><Icon name="triangle-alert"/><div>{text}</div></div> })
            }}
            {move || match (draft_error.get(), draft.get()) {
                (Some(error), _) => view! {
                    <ErrorBox message=format!("Не удалось подготовить письмо: {error}")/>
                    <div><button class="btn btn--s" on:click=move |_| load()>"Запросить ещё раз"</button></div>
                }.into_any(),
                (None, None) => view! { <Loading text="Готовим письмо…"/> }.into_any(),
                (None, Some(d)) => {
                    let recipient = match &d {
                        Draft::Letter(l) => {
                            let named = !l.to_name.trim().is_empty();
                            let name = company_title(&l.to_name);
                            let about: Vec<String> = [
                                (!l.subject.trim().is_empty()).then(|| format!("Тема письма: «{}»", l.subject.trim())),
                                l.due_date.map(|d| format!("срок ответа в письме — до {}", format::date_words(d))),
                            ].into_iter().flatten().collect();
                            Some(view! {
                                <div class="letter-to">
                                    {if named {
                                        view! {
                                            <div class="letter-to__row">
                                                <span class="muted">"Кому"</span>
                                                <b>{name}</b>
                                                {move || company.with(Option::is_some).then(|| view! { <span class="muted">"· выбрана вручную"</span> })}
                                                <span class="spacer"></span>
                                                <button class="btn btn--ghost btn--s" on:click=move |_| picking.update(|p| *p = !*p)>
                                                    {move || if picking.get() { "Оставить эту компанию" } else { "Выбрать другую компанию" }}
                                                </button>
                                            </div>
                                            <label class="field">
                                                <span class="field__label">"Почта получателя"</span>
                                                <input class="input" type="email" prop:value=move || email.get()
                                                    on:input=move |e| email.set(event_target_value(&e))/>
                                                {move || email.with(|e| e.trim().is_empty()).then(|| view! {
                                                    <span class="field__hint">"В справочнике почты этой компании нет: впишите адрес, на который отправляете письмо."</span>
                                                })}
                                                {(!about.is_empty()).then(|| view! { <span class="field__hint">{about.join(" · ")}</span> })}
                                            </label>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <div class="note"><Icon name="triangle-alert"/>
                                                <div>"Управляющая компания этого дома неизвестна. Найдите её ниже — письмо подготовится для неё заново."</div>
                                            </div>
                                        }.into_any()
                                    }}
                                    {move || (picking.get() || !named).then(|| view! {
                                        <CompanyPicker on_pick=Callback::new(move |c: CompanyBrief| {
                                            company.set(Some(c));
                                            picking.set(false);
                                            load();
                                        })/>
                                    })}
                                </div>
                            })
                        }
                        Draft::CitizenAnswer(_) => None,
                    };
                    let apartment = matches!(&d, Draft::Letter(l) if l.apartment_included);
                    let citizen = matches!(d, Draft::CitizenAnswer(_));
                    view! {
                        {recipient}
                        <label class="field">
                            <span class="field__label">"Текст письма"</span>
                            <textarea class="textarea textarea--letter" node_ref=field spellcheck="true" prop:value=move || body.get()
                                on:input=move |e| { body.set(event_target_value(&e)); edited.set(true); copied.set(None); }></textarea>
                        </label>
                        {if citizen {
                            view! {
                                <label class="check">
                                    <input type="checkbox" prop:checked=move || is_final.get() on:change=move |e| is_final.set(event_target_checked(&e))/>
                                    <span>"Это итоговый ответ"<span class="muted">" — после него обращение можно закрывать. Без отметки ответ считается промежуточным."</span></span>
                                </label>
                            }.into_any()
                        } else {
                            view! {
                                {move || {
                                    let found = findings();
                                    if found.is_empty() {
                                        let text = if edited.get() {
                                            "Персональных данных в письме не найдено: текст проверен заново после правки"
                                        } else {
                                            "Персональных данных в письме не найдено"
                                        };
                                        view! { <div class="checkline"><Icon name="circle-check"/><span>{text}</span></div> }.into_any()
                                    } else {
                                        view! {
                                            <div class="checkline checkline--bad" role="alert">
                                                <Icon name="triangle-alert"/>
                                                <span>{format!("В письме остались персональные данные: {}. Уберите их перед отправкой.", found.join(", "))}</span>
                                            </div>
                                        }.into_any()
                                    }
                                }}
                                {apartment.then(|| view! {
                                    <div class="field__hint">"Номер квартиры в письме оставлен: без него управляющая компания не найдёт место проблемы."</div>
                                })}
                            }.into_any()
                        }}
                    }.into_any()
                }
            }}
            {move || save.error.get().map(|e| view! { <ErrorBox message=format!("Не удалось сохранить: {e}")/> })}
        </Modal>
    }
}

/// Поиск управляющей компании по названию или ИНН: нужен, когда компания дома неизвестна или указана неверно.
#[component]
fn CompanyPicker(on_pick: Callback<CompanyBrief>) -> impl IntoView {
    let text = RwSignal::new(String::new());
    // запрос уходит не на каждую букву, а когда набор приостановился
    let search = RwSignal::new(String::new());
    let typed = StoredValue::new(0u32);
    let input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(el) = input.get() {
            let _ = el.focus();
        }
    });
    let found = use_query(
        move || search.get(),
        |search| async move { api::get_with::<Vec<CompanyBrief>, _>("/api/companies", &CompanySearchQuery { search, limit: Some(8) }).await },
    );
    let on_input = move |e| {
        let value = event_target_value(&e);
        text.set(value.clone());
        let no = typed.get_value().wrapping_add(1);
        typed.set_value(no);
        set_timeout(
            move || {
                if typed.try_get_value() == Some(no) {
                    search.try_set(value.trim().to_string());
                }
            },
            Duration::from_millis(250),
        );
    };
    view! {
        <div class="picker">
            <label class="field">
                <span class="field__label">"Найти управляющую компанию"</span>
                <input class="input" node_ref=input placeholder="Название или ИНН" prop:value=move || text.get() on:input=on_input/>
            </label>
            {move || match (found.data.get(), found.error.get()) {
                (Some(list), _) if list.is_empty() => view! { <p class="muted picker__empty">"Компаний с таким названием или ИНН нет"</p> }.into_any(),
                (Some(list), _) => view! {
                    <ul class="picker__list" class:is-stale=move || found.loading.get()>
                        {list.into_iter().map(|c| {
                            let about: Vec<String> = [
                                Some(format!("ИНН {}", c.inn)),
                                c.territory.clone().filter(|t| !t.trim().is_empty()),
                                Some(c.email.clone().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "почты в справочнике нет".to_string())),
                            ].into_iter().flatten().collect();
                            let name = company_title(&c.name);
                            view! {
                                <li>
                                    <button class="menu__item" on:click=move |_| on_pick.run(c.clone())>
                                        <span class="picker__name">{name}<small>{about.join(" · ")}</small></span>
                                    </button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                }.into_any(),
                (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                _ => view! { <Loading text="Ищем компании…"/> }.into_any(),
            }}
        </div>
    }
}
