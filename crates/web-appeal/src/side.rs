//! Правая колонка: что уже делается по дому, подсказки, управляющая компания, дом за 90 дней.
//! Только то, что нужно для решения; остальное — в карточке дома.
use chrono::Days;
use dto::{CitizenStatus, DraftKind, RelatedAppeal, TimelineKind, UkStatus};
use inspector_web_ui::prelude::*;

use crate::model::{Appeal, LetterRequest, Target, can_act, company_title, led_by, use_card};

/// «от 2 жильцов»: родительный падеж после «от».
const FROM_PEOPLE: [&str; 3] = ["жильца", "жильцов", "жильцов"];

#[component]
pub(crate) fn Side(appeal: Appeal) -> impl IntoView {
    let active = use_app().can_edit_appeals() && can_act(&appeal);
    view! {
        <aside class="side" aria-label="Дом">
            <Related appeal=appeal.clone()/>
            {active.then(|| view! { <Hints appeal=appeal.clone()/> })}
            <Company appeal=appeal.clone()/>
            <House appeal=appeal/>
        </aside>
    }
}

/// Что сделано по соседнему обращению; `None` — работа не начата.
fn progress(r: &RelatedAppeal) -> Option<String> {
    if let Some(date) = r.knm_date {
        return Some(format!("проверка {}", format::date_short(date)));
    }
    let text = match (r.uk_status, r.citizen_status) {
        (UkStatus::Waiting, _) => match r.uk_due {
            Some(due) => format!("ждём ответа УК до {}", format::date_short(due)),
            None => "ждём ответа УК".to_string(),
        },
        (UkStatus::Overdue, _) => "УК не ответила в срок".to_string(),
        (UkStatus::Fixed, _) => "УК ответила: устранено".to_string(),
        (UkStatus::NotFixed, _) => "УК ответила: не устранено".to_string(),
        (UkStatus::LetterSent, _) => "в УК направлено письмо".to_string(),
        (UkStatus::NoRequest, CitizenStatus::Final) => "заявителю отправлен итоговый ответ".to_string(),
        (UkStatus::NoRequest, CitizenStatus::Interim) => "заявителю отправлен промежуточный ответ".to_string(),
        (UkStatus::NoRequest, CitizenStatus::NoAnswer) => return None,
    };
    Some(text)
}

/// «По этому дому уже работают»: до трёх открытых обращений того же дома со ссылками и состоянием.
#[component]
fn Related(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    let here = routes::here();
    let related = appeal.related_open.clone();
    if related.is_empty() {
        return ().into_any();
    }
    let house = appeal.house.as_ref().map(|h| h.id);
    let total = related.len();
    let related = StoredValue::new(related);
    view! {
        <div class="note note--info">
            <Icon name="info"/>
            <div>
                {move || {
                    let me = app.inspector.get();
                    let rows = related.get_value();
                    // «уже работают» — если работа начата или обращение ведёт кто-то другой
                    let busy = rows.iter().any(|r| progress(r).is_some() || r.assignee != Some(me));
                    let title = if busy {
                        "По этому дому уже работают.".to_string()
                    } else {
                        format!("По этому дому у вас ещё {}.", format::count(total as i64, format::APPEALS))
                    };
                    view! {
                        <b>{title}</b>
                        <ul class="related">
                            {rows.into_iter().take(3).map(|r| {
                                let state = match (progress(&r), r.assignee == Some(me)) {
                                    (Some(done), true) => done,
                                    (Some(done), false) => format!("{done}, {}", led_by(app, r.assignee)),
                                    (None, _) => led_by(app, r.assignee),
                                };
                                view! {
                                    <li>
                                        <A href=move || routes::with_back(&routes::appeal(r.id), &here.get())>{format!("№ {}", r.id)}</A>
                                        {format!(" «{}» — {state}", r.problem.label)}
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    }
                }}
                {(total > 3).then(|| house.map(|id| view! {
                    <div class="related__more">
                        {format!("И ещё {}: ", total - 3)}<A href=move || routes::with_back(&routes::house(id), &here.get())>"все обращения дома"</A>
                    </div>
                }))}
            </div>
        </div>
    }
    .into_any()
}

/// Подсказки сервера — по одной спокойной заметке. У подсказки с готовым письмом — кнопка, которая его открывает.
#[component]
fn Hints(appeal: Appeal) -> impl IntoView {
    let card = use_card();
    let demo_prescription = appeal.house.as_ref().is_some_and(|h| h.active_prescriptions.iter().any(|p| p.is_demo));
    appeal
        .hints
        .iter()
        // об отсутствии УК говорит карточка «Управляющая компания» ниже — второй раз не повторяем
        .filter(|h| h.code != "no_uk")
        .map(|h| {
            let demo = (h.code == "prescription_same" && demo_prescription).then(|| view! { " "<DemoTag/> });
            let button = h.suggest.as_ref().map(|s| {
                let (label, request) = match s.draft {
                    DraftKind::UkRequest => ("Подготовить запрос в УК", LetterRequest::uk_request()),
                    DraftKind::InfoLetter => ("Подготовить информационное письмо", LetterRequest::info_letter()),
                    DraftKind::CitizenAnswer => ("Подготовить ответ заявителю", LetterRequest::citizen_answer(s.citizen_kind)),
                };
                view! { <button class="btn btn--s note__action" on:click=move |_| card.open(Target::Letter(request))>{label}</button> }
            });
            view! {
                <div class="note note--info">
                    <Icon name="info"/>
                    <div>{h.text.clone()}{demo}{button}</div>
                </div>
            }
        })
        .collect_view()
}

/// «Управляющая компания»: название, почта, рейтинг. Нет компании или дома — сказано словами и предложено выбрать.
#[component]
fn Company(appeal: Appeal) -> impl IntoView {
    let card = use_card();
    let a = appeal;
    let pick = (use_app().can_edit_appeals() && can_act(&a)).then(|| view! {
        <button class="btn btn--s side__action" on:click=move |_| card.open(Target::Letter(LetterRequest::choose_company()))>
            "Выбрать компанию"
        </button>
    });
    let Some(house) = a.house.as_ref() else {
        let address = a.address.clone().filter(|s| !s.trim().is_empty());
        let text = match address {
            Some(address) => format!(
                "Адрес из обращения — «{}» — в реестре домов не нашёлся. Поэтому управляющая компания и история дома неизвестны.",
                address.trim()
            ),
            None => "В обращении нет адреса, поэтому управляющая компания и история дома неизвестны.".to_string(),
        };
        return view! {
            <div class="card"><div class="card__body">
                <h3>"Дом не определён"</h3>
                <div class="side__text">{text}</div>
                {pick}
            </div></div>
        }
        .into_any();
    };
    let Some(uk) = house.uk.as_ref() else {
        let missing = "В реестре лицензий управляющая компания этого дома не найдена.";
        return view! {
            <div class="card"><div class="card__body">
                <h3>"Управляющая компания"</h3>
                // предупреждение — только пока с обращением работают; у закрытого это просто сведение
                {if can_act(&a) {
                    view! { <div class="note"><Icon name="triangle-alert"/><div>{missing}</div></div> }.into_any()
                } else {
                    view! { <div class="side__text">{missing}</div> }.into_any()
                }}
                {pick}
            </div></div>
        }
        .into_any();
    };
    let rating = uk.rating_score.map(|score| match uk.rating_rank {
        Some(rank) => format!("{score} из 100 · {rank}-е место"),
        None => format!("{score} из 100"),
    });
    // адрес в реестре может отличаться от написанного в обращении: дом «57–63», а пишут «59»
    let registry = format::address_short(&house.address);
    let differs = a.address.as_deref().map(format::address_short).is_some_and(|own| own.to_lowercase() != registry.to_lowercase());
    let title = company_title(&uk.name);
    let company_href = routes::company(&uk.inn);
    let here = routes::here();
    view! {
        <div class="card"><div class="card__body">
            <h3>"Управляющая компания"</h3>
            <A href=move || routes::with_back(&company_href, &here.get()) attr:class="side__big">{title}</A>
            <dl class="kv">
                <dt>"Почта"</dt>
                <dd>{match uk.email.clone().filter(|e| !e.trim().is_empty()) {
                    Some(email) => view! { <span class="side__mail">{email}</span> }.into_any(),
                    None => view! { <span class="muted">"нет в справочнике"</span> }.into_any(),
                }}</dd>
                {rating.map(|r| view! { <dt>"Рейтинг"</dt><dd>{r}</dd> })}
                {differs.then(|| view! { <dt>"Дом"</dt><dd>{format!("{registry} в реестре")}</dd> })}
            </dl>
        </div></div>
    }
    .into_any()
}

/// «Дом за 90 дней»: сколько обращений и от скольких жильцов, четыре последние записи ленты, действующие предписания.
#[component]
fn House(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    let here = routes::here();
    let Some(house) = appeal.house.clone() else { return ().into_any() };
    let house_id = house.id;
    let stats = house.stats.clone();
    let summary = if stats.appeals_90d > 0 {
        view! {
            <div>
                <b>{format::count(stats.appeals_90d, format::APPEALS)}</b>" "
                <span class="secondary">{format!("от {}", format::count(stats.applicants_90d, FROM_PEOPLE))}</span>
            </div>
        }
        .into_any()
    } else {
        view! { <div class="secondary">"Обращений не было"</div> }.into_any()
    };
    let prescriptions = StoredValue::new(house.active_prescriptions);
    let rows = move || {
        let since = app.today().and_then(|t| t.checked_sub_days(Days::new(90)));
        // действующие предписания идут отдельными строками ниже: в ленте их не повторяем
        let listed_below = |title: Option<&str>| {
            prescriptions.with_value(|list| list.iter().any(|p| title.is_some_and(|t| t.contains(&p.id))))
        };
        let recent = appeal
            .house_timeline
            .iter()
            .filter(|t| !(t.kind == TimelineKind::Prescription && listed_below(t.title.as_deref())))
            .filter(|t| matches!((t.date, since), (Some(d), Some(s)) if d >= s))
            .take(4)
            .map(|t| {
                let what = t.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| t.text.clone());
                let date = t.date.map(format::date_short).unwrap_or_default();
                // выдуманные для показа предписания помечены «демо»
                let demo = (t.demo == Some(true)).then(|| view! { " "<DemoTag/> });
                let what = match t.appeal_id {
                    Some(id) => view! { <A href=move || routes::with_back(&routes::appeal(id), &here.get())>{what}</A>{demo} }.into_any(),
                    None => view! { <span>{what}{demo}</span> }.into_any(),
                };
                view! { <li><time>{date}</time>{what}</li> }
            })
            .collect_view();
        let active = prescriptions.with_value(|list| {
            list.iter()
                .map(|p| {
                    view! {
                        <li>
                            <time>{format::date_short(p.issued_date)}</time>
                            <span>{format!("Предписание «{}» до {} ", p.violation_type, format::date_words(p.deadline_date))}<DemoTag/></span>
                        </li>
                    }
                })
                .collect_view()
        });
        view! { {recent}{active} }
    };
    view! {
        <div class="card"><div class="card__body">
            <h3>"Дом за 90 дней"</h3>
            {summary}
            <ul class="tl side__tl">{rows}</ul>
            <A href=move || routes::with_back(&routes::house(house_id), &here.get()) attr:class="linkmore side__more">"Вся история дома"<Icon name="arrow-right" class="icon--s"/></A>
        </div></div>
    }
    .into_any()
}
