//! «Входящие» администратора: обращения по колонкам-этапам, письмо в УК и администрацию, ответ с доказательствами,
//! закрытие «устранено» или передача инспектору. Колонки считает сервер (`GET /api/inbox`).
use dto::{
    EvidenceKind, HandoverOptions, InboxAnswerBody, InboxCitizenDraft, InboxCloseBody, InboxHandoverBody, InboxItem, InboxParty,
    InboxPhase, InboxRecipients, InboxResponse, InboxSentBody,
};
use inspector_domain::anonymize::leaks;
use inspector_web_ui::prelude::*;
use leptos::task::spawn_local;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{use_navigate, use_query_map};
use serde::Serialize;
use std::collections::BTreeMap;

/// Сколько обращений в колонке показываем сразу и на сколько увеличиваем по кнопке «Показать ещё».
const PAGE: u32 = 40;

#[derive(Serialize, Clone, PartialEq)]
struct InboxQuery {
    district: Option<String>,
    order: Option<String>,
    limit: Option<u32>,
}

fn inbox_href(district: Option<&str>, desc: bool, id: Option<i64>) -> String {
    let mut params = BTreeMap::new();
    if let Some(code) = district {
        params.insert("district", code.to_string());
    }
    if desc {
        params.insert("order", "desc".to_string());
    }
    if let Some(id) = id {
        params.insert("id", id.to_string());
    }
    format!("{}{}", routes::INBOX, api::query_string(&params))
}

const COLUMNS: [(InboxPhase, &str, &str); 4] = [
    (InboxPhase::New, "Новые", "Запросов ещё нет"),
    (InboxPhase::Waiting, "Ждём ответа", "УК и администрация, срок — 3 рабочих дня"),
    (InboxPhase::Answered, "Ответ получен — решить", "Устранено или передать инспектору"),
    (InboxPhase::Overdue, "Просрочен ответ", "Срок вышел — передать инспектору"),
];

const WORKDAYS: [&str; 3] = ["рабочий день", "рабочих дня", "рабочих дней"];

/// «осталось 2 рабочих дня», «срок вышел 3 рабочих дня назад», «последний день».
fn wait_phrase(days: i64) -> String {
    match days {
        d if d < 0 => format!("срок вышел {} назад", format::count(-d, WORKDAYS)),
        0 => "последний день".into(),
        d => format!("осталось {}", format::count(d, WORKDAYS)),
    }
}

fn evidence_label(e: EvidenceKind) -> &'static str {
    match e {
        EvidenceKind::Photo => "фото",
        EvidenceKind::Act => "акт",
        EvidenceKind::None => "доказательств нет",
    }
}

fn party_label(p: InboxParty) -> &'static str {
    match p {
        InboxParty::Uk => "УК",
        InboxParty::Omsu => "администрация",
    }
}

#[component]
pub fn InboxPage() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Входящие")]);
    let query = use_query_map();
    let navigate = use_navigate();
    let district = Memo::new(move |_| query.read().get_str("district").filter(|d| !d.is_empty()).map(str::to_string));
    let desc = Memo::new(move |_| query.read().get_str("order") == Some("desc"));
    let selected = Memo::new(move |_| query.read().get_str("id").and_then(|v| v.parse::<i64>().ok()));
    let limit = RwSignal::new(PAGE);
    let board_scroll = RwSignal::new(0.0);
    let go = Callback::new(move |(district, desc, id): (Option<String>, bool, Option<i64>)| {
        let previous = selected.get_untracked();
        let narrow = window().inner_width().ok().and_then(|width| width.as_f64()).is_some_and(|width| width <= 1100.0);
        if narrow && previous.is_none() && id.is_some() {
            board_scroll.set(window().scroll_y().unwrap_or_default());
        }
        navigate(&inbox_href(district.as_deref(), desc, id), NavigateOptions { replace: true, scroll: false, ..Default::default() });
        if narrow && previous.is_some() != id.is_some() {
            let top = if id.is_some() { 0.0 } else { board_scroll.get_untracked() };
            request_animation_frame(move || window().scroll_to_with_x_and_y(0.0, top));
        }
    });
    let data = use_query(
        move || InboxQuery { district: district.get(), order: desc.get().then(|| "desc".to_string()), limit: Some(limit.get()) },
        |q| async move { api::get_with::<InboxResponse, _>("/api/inbox", &q).await },
    );
    let item_of = move |id: i64| Signal::derive(move || data.data.with(|d| d.as_ref().and_then(|d| d.items.iter().find(|i| i.id == id).cloned())));
    view! {
        <main class="page inbox">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Входящие"</h1>
                    <p class="page__sub">"Новые обращения проходят здесь запрос в УК и администрацию, и только потом попадают инспектору"</p>
                </div>
                <span class="spacer"></span>
                <label class="inbox__filter">
                    <span class="muted">"Округ"</span>
                    <select class="select" aria-label="Округ" on:change=move |e| {
                        let value = event_target_value(&e);
                        limit.set(PAGE);
                        go.run(((!value.is_empty()).then_some(value), desc.get_untracked(), None));
                    }>
                        <option value="" selected=move || district.get().is_none()>"Все округа"</option>
                        {move || data.data.with(|d| d.as_ref().map(|d| d.districts.clone()).unwrap_or_default()).into_iter().map(|d| {
                            let code = d.code.clone();
                            view! {
                                <option value=d.code.clone() selected=move || district.get().as_deref() == Some(code.as_str())>
                                    {format!("{} ({})", d.name, d.count)}
                                </option>
                            }
                        }).collect_view()}
                    </select>
                </label>
                <button type="button" class="btn btn--ghost" title="Сортировка по сроку ответа заявителю"
                    on:click=move |_| go.run((district.get_untracked(), !desc.get_untracked(), selected.get_untracked()))>
                    <Icon name="calendar-clock"/>
                    {move || if desc.get() { "Срок ответа заявителю: дальние сверху" } else { "Срок ответа заявителю: ближние сверху" }}
                </button>
            </div>
            <div class="inbox__layout" class:has-panel=move || selected.get().is_some()>
                <section class="inbox__board" aria-label="Колонки входящих">
                    {move || match (data.data.get(), data.error.get()) {
                        (Some(d), _) => COLUMNS.into_iter().map(|(phase, title, hint)| {
                            let total = match phase {
                                InboxPhase::New => d.counts.new,
                                InboxPhase::Waiting => d.counts.waiting,
                                InboxPhase::Answered => d.counts.answered,
                                InboxPhase::Overdue => d.counts.overdue,
                            };
                            let items: Vec<InboxItem> = d.items.iter().filter(|i| i.phase == phase).cloned().collect();
                            let more = total > items.len() as i64;
                            view! {
                                <div class=format!("inbox__col inbox__col--{}", phase.as_str())>
                                    <div class="inbox__colhead">
                                        <h2>{title}</h2><span class="inbox__total">{format::number(total)}</span>
                                    </div>
                                    <p class="inbox__hint">{hint}</p>
                                    <div class="inbox__cards">
                                        {if items.is_empty() {
                                            view! { <p class="inbox__empty">"Пусто"</p> }.into_any()
                                        } else {
                                            items.into_iter().map(|item| view! {
                                                <InboxCard item=item selected=selected go=Callback::new(move |id| go.run((district.get_untracked(), desc.get_untracked(), Some(id))))/>
                                            }).collect_view().into_any()
                                        }}
                                        {more.then(|| view! {
                                            <button type="button" class="btn btn--ghost btn--s" on:click=move |_| limit.update(|l| *l += PAGE)>
                                                {format!("Показать ещё (всего {})", format::number(total))}
                                            </button>
                                        })}
                                    </div>
                                </div>
                            }
                        }).collect_view().into_any(),
                        (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                        _ => view! { <Loading/> }.into_any(),
                    }}
                </section>
                // панель не зависит от данных списка: после каждого действия список перечитывается, а набранный текст остаётся
                {move || selected.get().map(|id| view! {
                    <DetailPanel id=id item=item_of(id)
                        close=Callback::new(move |_| go.run((district.get_untracked(), desc.get_untracked(), None)))/>
                })}
            </div>
        </main>
    }
}

#[component]
fn InboxCard(item: InboxItem, selected: Memo<Option<i64>>, go: Callback<i64>) -> impl IntoView {
    let id = item.id;
    let address = item.address.as_deref().map(format::address_short).unwrap_or_else(|| "адрес не указан".into());
    let status = match item.phase {
        InboxPhase::New => None,
        InboxPhase::Waiting | InboxPhase::Overdue => item.wait_days.map(wait_phrase),
        InboxPhase::Answered => item.answer.as_ref().map(|a| format!("ответ: {}, {}", party_label(a.from), evidence_label(a.evidence))),
    };
    let sent: Vec<String> = [("УК", item.uk_request.is_some()), ("администрация", item.omsu_request.is_some())]
        .into_iter().filter(|(_, ok)| *ok).map(|(who, _)| format!("{who} ✓")).collect();
    view! {
        <button type="button" class="inbox__card" aria-pressed=move || (selected.get() == Some(id)).to_string() on:click=move |_| go.run(id)>
            <span class="inbox__cardtop">
                <span class="num">{format!("№ {id}")}</span>
                <SeverityDot severity=item.severity.get() label=""/>
                <span class=due_chip_class(i64::from(item.days_left))>{format::reply_phrase(i64::from(item.days_left))}</span>
            </span>
            <span class="inbox__cardtitle">{item.problem.clone()}</span>
            <span class="inbox__cardaddr">{address}</span>
            <span class="inbox__cardmeta">
                {item.district_name.clone().map(|n| view! { <span>{n}</span> })}
                {(!sent.is_empty()).then(|| view! { <span>{sent.join(" · ")}</span> })}
            </span>
            {status.map(|s| view! { <span class="inbox__cardstatus">{s}</span> })}
        </button>
    }
}

/// Панель выбранного обращения: письмо → ответ → решение. Состояние (текст письма, выбор) живёт, пока обращение выбрано.
#[component]
fn DetailPanel(id: i64, item: Signal<Option<InboxItem>>, close: Callback<()>) -> impl IntoView {
    view! {
        <aside class="inbox__panel card" aria-label=format!("Обращение № {id}")>
            <div class="inbox__panelhead">
                <h2>{format!("Обращение № {id}")}</h2>
                <span class="spacer"></span>
                <A href=routes::with_back(&routes::appeal(id), routes::INBOX) attr:class="btn btn--ghost btn--s">
                    <Icon name="external-link"/>"Карточка"
                </A>
                <button class="iconbtn" aria-label="Закрыть панель" on:click=move |_| close.run(())><Icon name="x"/></button>
            </div>
            {move || match item.get() {
                None => view! {
                    <div class="note"><Icon name="info"/><div>"Этого обращения нет среди показанных: оно передано, закрыто или не попало в выбранный округ и размер списка."</div></div>
                }.into_any(),
                Some(it) => view! { <Summary item=it/> }.into_any(),
            }}
            <LetterSection id=id item=item/>
            <AnswerSection id=id item=item/>
            <DecisionSection id=id item=item close=close/>
        </aside>
    }
}

#[component]
fn Summary(item: InboxItem) -> impl IntoView {
    view! {
        <div class="inbox__summary">
            <div class="hstack hstack--wrap">
                <b>{item.problem.clone()}</b>
                <DueChip days=i64::from(item.days_left)/>
            </div>
            <div class="secondary">{item.address.clone().unwrap_or_else(|| "адрес не указан".into())}</div>
            <p class="inbox__text">{item.text.clone()}</p>
            <div class="muted">
                {format!("Поступило {} · ответить заявителю до {}", format::date_words(item.received), format::date_words(item.reply_due))}
                {item.district_name.clone().map(|n| format!(" · округ {n}"))}
            </div>
        </div>
    }
}

/// Шаг 1. Один черновик без персональных данных, два адресата; отметка отправки у каждого.
#[component]
fn LetterSection(id: i64, item: Signal<Option<InboxItem>>) -> impl IntoView {
    let draft_error = RwSignal::new(None::<String>);
    let body = RwSignal::new(String::new());
    let subject = RwSignal::new(String::new());
    let loaded = RwSignal::new(false);
    let edited = RwSignal::new(false);
    let server_check = RwSignal::new(Vec::<String>::new());
    let recipients = RwSignal::new(None::<InboxRecipients>);
    let uk_email = RwSignal::new(String::new());
    let omsu_email = RwSignal::new(String::new());
    let copied = RwSignal::new(false);
    spawn_local(async move {
        match api::post::<dto::Draft, _>(&format!("/api/appeals/{id}/draft"), &dto::DraftBody::default()).await {
            Ok(dto::Draft::Letter(l)) => {
                body.try_set(l.body);
                subject.try_set(l.subject);
                server_check.try_set(l.check);
                loaded.try_set(true);
            }
            Ok(_) => { draft_error.try_set(Some("Сервер вернул не письмо".into())); }
            Err(e) => { draft_error.try_set(Some(e.message)); }
        }
        match api::get::<InboxRecipients>(&format!("/api/inbox/{id}/recipients")).await {
            Ok(r) => {
                uk_email.try_set(r.uk_email.clone());
                omsu_email.try_set(r.omsu_email.clone());
                recipients.try_set(Some(r));
            }
            Err(e) => { draft_error.try_set(Some(e.message)); }
        }
    });
    let findings = move || -> Vec<String> {
        if edited.get() {
            body.with(|b| leaks(b, false)).into_iter().map(String::from).collect()
        } else {
            server_check.get()
        }
    };
    let copy_text = move |_| {
        let text = body.get_untracked();
        spawn_local(async move {
            copied.try_set(copy_to_clipboard(&text).await);
        });
    };
    view! {
        <section class="inbox__step">
            <h3><span class="inbox__n">"1"</span>"Запрос: УК и администрация муниципалитета"</h3>
            <p class="muted">"Один текст без персональных данных. Письмо уходит из вашей почты, здесь отмечаем отправку каждому адресату. Срок ответа — 3 рабочих дня."</p>
            {move || draft_error.get().map(|e| view! { <ErrorBox message=format!("Не удалось подготовить письмо: {e}")/> })}
            {move || (!loaded.get() && draft_error.get().is_none()).then(|| view! { <Loading text="Готовим письмо…"/> })}
            {move || loaded.get().then(|| view! {
                <label class="field">
                    <span class="field__label">"Текст письма"</span>
                    <textarea class="textarea textarea--letter" rows="10" spellcheck="true" prop:value=move || body.get()
                        on:input=move |e| { body.set(event_target_value(&e)); edited.set(true); copied.set(false); }></textarea>
                </label>
                {move || {
                    let found = findings();
                    if found.is_empty() {
                        view! { <div class="checkline"><Icon name="circle-check"/><span>"Персональных данных в письме не найдено"</span></div> }.into_any()
                    } else {
                        view! {
                            <div class="checkline checkline--bad" role="alert"><Icon name="triangle-alert"/>
                                <span>{format!("В письме остались персональные данные: {}. Уберите их перед отправкой.", found.join(", "))}</span></div>
                        }.into_any()
                    }
                }}
                <div class="hstack hstack--wrap">
                    <button class="btn btn--s" on:click=copy_text><Icon name="copy"/>"Скопировать текст"</button>
                    {move || copied.get().then(|| view! { <span class="checkline"><Icon name="check"/>"Текст скопирован"</span> })}
                </div>
            })}
            {move || loaded.get().then(|| view! {
                <Recipient id=id party=InboxParty::Uk item=item body=body subject=subject email=uk_email
                    name=Signal::derive(move || recipients.with(|r| r.as_ref().and_then(|r| r.uk_name.clone())))
                    blocked=Signal::derive(move || findings().len())/>
                <Recipient id=id party=InboxParty::Omsu item=item body=body subject=subject email=omsu_email
                    name=Signal::derive(move || recipients.with(|r| r.as_ref().and_then(|r| r.omsu_name.clone())))
                    blocked=Signal::derive(move || findings().len())/>
            })}
        </section>
    }
}

/// Один адресат: название, почта (если её нет в справочнике — поле для ввода), «Открыть в почте», «Отправлено».
#[component]
fn Recipient(
    id: i64,
    party: InboxParty,
    item: Signal<Option<InboxItem>>,
    body: RwSignal<String>,
    subject: RwSignal<String>,
    email: RwSignal<String>,
    name: Signal<Option<String>>,
    blocked: Signal<usize>,
) -> impl IntoView {
    let save = Mutation::new();
    let title = match party {
        InboxParty::Uk => "Управляющая компания",
        InboxParty::Omsu => "Администрация муниципалитета",
    };
    let sent = move || item.with(|i| {
        let i = i.as_ref()?;
        match party {
            InboxParty::Uk => i.uk_request.clone(),
            InboxParty::Omsu => i.omsu_request.clone(),
        }
    });
    let mailto = move || {
        format!(
            "mailto:{}?subject={}",
            String::from(js_sys::encode_uri(email.get().trim())),
            String::from(js_sys::encode_uri_component(&subject.get()))
        )
    };
    let can_send = move || !save.busy.get() && blocked.get() == 0 && !body.with(|b| b.trim().is_empty()) && name.with(Option::is_some);
    let send = move |_| {
        if !can_send() {
            return;
        }
        let payload = InboxSentBody {
            to: party,
            to_email: email.get_untracked().trim().to_string(),
            to_name: name.get_untracked().unwrap_or_default(),
            body: body.get_untracked().trim().to_string(),
        };
        let toast = save.toaster;
        save.run(async move { api::post::<InboxItem, _>(&format!("/api/inbox/{id}/sent"), &payload).await }, move |_| {
            toast.show(match party {
                InboxParty::Uk => "Запрос в УК отмечен отправленным",
                InboxParty::Omsu => "Запрос в администрацию отмечен отправленным",
            });
        });
    };
    view! {
        <div class="inbox__rcpt">
            <div class="inbox__rcpthead">
                <b>{title}</b>
                {move || match name.get() {
                    Some(n) => view! { <span>{if party == InboxParty::Uk { format::company_short(&n) } else { n }}</span> }.into_any(),
                    None => view! { <span class="muted">"не найдена"</span> }.into_any(),
                }}
            </div>
            <label class="field">
                <span class="field__label">"Почта получателя"</span>
                <input class="input" type="email" prop:value=move || email.get() on:input=move |e| email.set(event_target_value(&e))/>
                {move || email.with(|e| e.trim().is_empty()).then(|| view! {
                    <span class="field__hint">"В справочнике почты нет: впишите адрес, на который отправляете письмо."</span>
                })}
            </label>
            {move || name.with(Option::is_none).then(|| view! {
                <div class="note"><Icon name="triangle-alert"/><div>{match party {
                    InboxParty::Uk => "Управляющая компания дома неизвестна: письмо в УК отметить нельзя. Откройте карточку и выберите компанию.",
                    InboxParty::Omsu => "Округ обращения не определился: адресата-администрацию подобрать нельзя.",
                }}</div></div>
            })}
            <div class="hstack hstack--wrap">
                <a class="btn btn--s" href=mailto aria-disabled=move || email.with(|e| e.trim().is_empty()).to_string()
                    on:click=move |e| if email.with(|v| v.trim().is_empty()) { e.prevent_default() }>
                    <Icon name="mail"/>"Открыть в почте"
                </a>
                <button class="btn btn--primary btn--s" disabled=move || !can_send() on:click=send>
                    {move || match (sent(), save.busy.get()) {
                        (_, true) => "Сохраняем…".to_string(),
                        (Some(_), _) => "Отправлено ещё раз".to_string(),
                        (None, _) => "Отметить отправленным".to_string(),
                    }}
                </button>
                {move || sent().map(|s| view! {
                    <span class="checkline"><Icon name="check"/>{format!("Отправлено {} · ответ до {}", format::date_words(s.sent), format::date_words(s.due))}</span>
                })}
            </div>
            {move || save.error.get().map(|e| view! { <ErrorBox message=e/> })}
        </div>
    }
}

/// Шаг 2. Ответ получен: от кого и есть ли доказательства.
#[component]
fn AnswerSection(id: i64, item: Signal<Option<InboxItem>>) -> impl IntoView {
    let save = Mutation::new();
    let from = RwSignal::new(InboxParty::Uk);
    let evidence = RwSignal::new(None::<EvidenceKind>);
    let note = RwSignal::new(String::new());
    let requested = move || item.with(|i| i.as_ref().is_some_and(|i| i.uk_request.is_some() || i.omsu_request.is_some()));
    let answered = move || item.with(|i| i.as_ref().and_then(|i| i.answer.clone()));
    let submit = move |_| {
        let Some(evidence) = evidence.get_untracked() else { return };
        let payload = InboxAnswerBody { from: from.get_untracked(), evidence, note: note.get_untracked().trim().to_string() };
        let toast = save.toaster;
        save.run(async move { api::post::<InboxItem, _>(&format!("/api/inbox/{id}/answer"), &payload).await }, move |_| {
            toast.show("Ответ отмечен полученным");
        });
    };
    view! {
        <section class="inbox__step">
            <h3><span class="inbox__n">"2"</span>"Ответ получен"</h3>
            {move || match (answered(), requested()) {
                (Some(a), _) => view! {
                    <div class="checkline"><Icon name="check"/>
                        <span>{format!("Ответ {} от {}: {}{}", party_label(a.from), format::date_words(a.date), evidence_label(a.evidence),
                            if a.note.is_empty() { String::new() } else { format!(" · {}", a.note) })}</span></div>
                }.into_any(),
                (None, false) => view! { <p class="muted">"Станет доступно, когда отправлен хотя бы один запрос."</p> }.into_any(),
                (None, true) => view! {
                    <fieldset class="kinds">
                        <legend class="field__label">"Кто ответил"</legend>
                        {[InboxParty::Uk, InboxParty::Omsu].into_iter().map(|p| view! {
                            <label class="check"><input type="radio" name=format!("from-{id}") prop:checked=move || from.get() == p on:change=move |_| from.set(p)/>
                                <span>{match p { InboxParty::Uk => "Управляющая компания", InboxParty::Omsu => "Администрация" }}</span></label>
                        }).collect_view()}
                    </fieldset>
                    <fieldset class="kinds">
                        <legend class="field__label">"Есть доказательства"</legend>
                        {[(EvidenceKind::Photo, "Фото"), (EvidenceKind::Act, "Акт"), (EvidenceKind::None, "Нет")].into_iter().map(|(e, label)| view! {
                            <label class="check"><input type="radio" name=format!("evidence-{id}") prop:checked=move || evidence.get() == Some(e)
                                on:change=move |_| evidence.set(Some(e))/><span>{label}</span></label>
                        }).collect_view()}
                    </fieldset>
                    <label class="field">
                        <span class="field__label">"Заметка (необязательно)"</span>
                        <input class="input" prop:value=move || note.get() on:input=move |e| note.set(event_target_value(&e))/>
                    </label>
                    <div class="hstack">
                        <button class="btn btn--primary btn--s" disabled=move || evidence.get().is_none() || save.busy.get() on:click=submit>"Отметить ответ полученным"</button>
                        {move || evidence.get().is_none().then(|| view! { <span class="muted">"Отметьте, есть ли фото или акт"</span> })}
                    </div>
                }.into_any(),
            }}
            {move || save.error.get().map(|e| view! { <ErrorBox message=e/> })}
        </section>
    }
}

/// Шаг 3. Решение: «устранено» (только с доказательствами) или передача инспектору.
#[component]
fn DecisionSection(id: i64, item: Signal<Option<InboxItem>>, close: Callback<()>) -> impl IntoView {
    #[derive(Clone, Copy, PartialEq)]
    enum Choice {
        Fixed,
        NotFixed,
    }
    let choice = RwSignal::new(None::<Choice>);
    view! {
        <section class="inbox__step">
            <h3><span class="inbox__n">"3"</span>"Решение"</h3>
            {move || match item.with(|i| i.as_ref().map(|i| (i.phase, i.answer.clone()))) {
                Some((InboxPhase::Answered, Some(answer))) => {
                    let proven = answer.evidence != EvidenceKind::None;
                    view! {
                        <div class="hstack hstack--wrap">
                            <button class="btn btn--s" disabled=!proven aria-pressed=move || (choice.get() == Some(Choice::Fixed)).to_string()
                                on:click=move |_| choice.set(Some(Choice::Fixed))>
                                <Icon name="circle-check"/>"Устранено"
                            </button>
                            <button class="btn btn--s" aria-pressed=move || (choice.get() == Some(Choice::NotFixed)).to_string()
                                on:click=move |_| choice.set(Some(Choice::NotFixed))>
                                <Icon name="shuffle"/>"Не устранено — передать инспектору"
                            </button>
                        </div>
                        {(!proven).then(|| view! {
                            <div class="note"><Icon name="triangle-alert"/>
                                <div>"Доказательств нет (ни фото, ни акта), поэтому закрыть как «устранено» нельзя. Передайте обращение инспектору."</div></div>
                        })}
                        {move || match choice.get() {
                            Some(Choice::Fixed) => view! { <CloseBlock id=id close=close/> }.into_any(),
                            Some(Choice::NotFixed) => view! { <HandoverBlock id=id close=close reason="Ответ получен, нарушение не устранено."/> }.into_any(),
                            None => ().into_any(),
                        }}
                    }.into_any()
                }
                Some((InboxPhase::Overdue, _)) => view! {
                    <div class="note"><Icon name="triangle-alert"/><div>"Срок ответа прошёл, ответа нет. Передайте обращение инспектору своего округа."</div></div>
                    <HandoverBlock id=id close=close reason="Срок ответа на запрос прошёл."/>
                }.into_any(),
                Some((InboxPhase::Waiting, _)) => view! { <p class="muted">"Ждём ответа. Когда ответ придёт — отметьте его выше; если срок пройдёт без ответа, обращение уйдёт в колонку «Просрочен ответ»."</p> }.into_any(),
                _ => view! { <p class="muted">"Решение появится, когда придёт ответ или пройдёт срок ответа."</p> }.into_any(),
            }}
        </section>
    }
}

/// «Устранено»: шаблон ответа заявителю и закрытие.
#[component]
fn CloseBlock(id: i64, close: Callback<()>) -> impl IntoView {
    let save = Mutation::new();
    let text = RwSignal::new(String::new());
    let loaded = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    spawn_local(async move {
        match api::get::<InboxCitizenDraft>(&format!("/api/inbox/{id}/citizen-draft")).await {
            Ok(d) => {
                text.try_set(d.body);
                loaded.try_set(true);
            }
            Err(e) => { error.try_set(Some(e.message)); }
        }
    });
    let submit = move |_| {
        let payload = InboxCloseBody { body: text.get_untracked().trim().to_string() };
        let toast = save.toaster;
        save.run(async move { api::post::<serde_json::Value, _>(&format!("/api/inbox/{id}/close"), &payload).await }, move |_| {
            toast.show("Ответ заявителю отмечен отправленным, обращение закрыто");
            close.run(());
        });
    };
    view! {
        <div class="inbox__sub">
            <p class="muted">"Ответ заявителю подготовлен по шаблону: проверьте текст. Он уходит не отсюда: здесь отметка об отправке и закрытие обращения."</p>
            {move || error.get().map(|e| view! { <ErrorBox message=e/> })}
            {move || (!loaded.get() && error.get().is_none()).then(|| view! { <Loading text="Готовим ответ…"/> })}
            {move || loaded.get().then(|| view! {
                <textarea class="textarea textarea--letter" rows="9" spellcheck="true" prop:value=move || text.get()
                    on:input=move |e| text.set(event_target_value(&e))></textarea>
                <div class="hstack hstack--wrap">
                    <button class="btn btn--s" on:click=move |_| { let t = text.get_untracked(); spawn_local(async move { copy_to_clipboard(&t).await; }); }>
                        <Icon name="copy"/>"Скопировать"</button>
                    <button class="btn btn--primary btn--s" disabled=move || save.busy.get() || text.with(|t| t.trim().is_empty()) on:click=submit>
                        {move || if save.busy.get() { "Закрываем…" } else { "Ответ отправлен — закрыть обращение" }}
                    </button>
                </div>
            })}
            {move || save.error.get().map(|e| view! { <ErrorBox message=e/> })}
        </div>
    }
}

/// «Передать инспектору»: выбор из закреплённых за округом, по умолчанию наименее загруженный.
#[component]
fn HandoverBlock(id: i64, close: Callback<()>, reason: &'static str) -> impl IntoView {
    let app = use_app();
    let save = Mutation::new();
    let options = RwSignal::new(None::<HandoverOptions>);
    let chosen = RwSignal::new(None::<i32>);
    let note = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    spawn_local(async move {
        match api::get::<HandoverOptions>(&format!("/api/inbox/{id}/handover")).await {
            Ok(o) => {
                chosen.try_set(o.default);
                options.try_set(Some(o));
            }
            Err(e) => { error.try_set(Some(e.message)); }
        }
    });
    let submit = move |_| {
        let payload = InboxHandoverBody { inspector: chosen.get_untracked(), note: note.get_untracked().trim().to_string() };
        let toast = save.toaster;
        save.run(async move { api::post::<serde_json::Value, _>(&format!("/api/inbox/{id}/handover"), &payload).await }, move |_| {
            toast.show("Обращение передано инспектору и появилось в его плане");
            close.run(());
        });
    };
    view! {
        <div class="inbox__sub">
            {move || error.get().map(|e| view! { <ErrorBox message=e/> })}
            {move || match options.get() {
                None if error.get().is_none() => view! { <Loading text="Подбираем инспекторов…"/> }.into_any(),
                None => ().into_any(),
                Some(o) => {
                    let place = o.district_name.clone().map(|n| format!("округом «{n}»")).unwrap_or_else(|| "округом обращения".into());
                    let hint = if o.fallback {
                        format!("За {place} никто не закреплён: показаны все инспекторы.")
                    } else {
                        format!("Закреплённые за {place}, от наименее загруженного. Предложен первый.")
                    };
                    let default = o.default;
                    view! {
                        <label class="field">
                            <span class="field__label">"Кому передать"</span>
                            <select class="select" on:change=move |e| chosen.set(event_target_value(&e).parse().ok())>
                                {o.inspectors.iter().map(|c| {
                                    let (cid, label) = (c.id, format!("{} — у него {}{}", c.name, format::count(c.open, format::APPEALS),
                                        if Some(c.id) == default { " (по умолчанию)" } else { "" }));
                                    view! { <option value=cid.to_string() selected=Some(cid) == default>{label}</option> }
                                }).collect_view()}
                            </select>
                            <span class="field__hint">{hint}</span>
                        </label>
                    }.into_any()
                }
            }}
            <label class="field">
                <span class="field__label">"Заметка инспектору (необязательно)"</span>
                <input class="input" placeholder=reason prop:value=move || note.get() on:input=move |e| note.set(event_target_value(&e))/>
            </label>
            <div class="hstack">
                <button class="btn btn--primary btn--s" disabled=move || save.busy.get() || chosen.get().is_none() on:click=submit>
                    {move || match chosen.get() {
                        Some(c) if !save.busy.get() => format!("Передать: {}", app.inspector_name(c)),
                        _ => "Передать инспектору".to_string(),
                    }}
                </button>
            </div>
            {move || save.error.get().map(|e| view! { <ErrorBox message=e/> })}
        </div>
    }
}
