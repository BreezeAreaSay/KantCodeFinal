//! Мой день: стартовый экран инспектора. Слева — план на сегодня (дела по порядку, у следующего — причина и кнопка),
//! справа — карта его обращений с горячими домами и три итога: неделя, «одним письмом», «заметить раньше».
//! Всё приходит одним запросом `GET /api/overview`.
mod map;

use chrono::{Datelike, NaiveDate};
use dto::{Batch, BatchDraftBody, EventType, HotHouse, InspectorId, LetterDraft, NewEventBody, Overview, OverviewQuery, PlanItem, Since, WeekDay, WeekResult};
use inspector_web_ui::prelude::*;
use map::{Dot, Filter, HomeMap, Ring, Scene};

/// Ответ сервера вместе с номером специалиста, для которого он пришёл: после смены специалиста
/// на экране ещё прежние данные, и их надо приглушить, пока не придут новые.
type Day = Query<(InspectorId, Overview)>;

fn day<T>(q: Day, f: impl FnOnce(&Overview) -> T) -> Option<T> {
    q.data.with(|d| d.as_ref().map(|(_, o)| f(o)))
}

const DEALS: [&str; 3] = ["дело", "дела", "дел"];
const URGENT: [&str; 3] = ["срочное", "срочных", "срочных"];
const NEW: [&str; 3] = ["новое обращение", "новых обращения", "новых обращений"];
const UK_ANSWERS: [&str; 3] = ["ответ УК", "ответа УК", "ответов УК"];
const RESIDENTS: [&str; 3] = ["жилец", "жильца", "жильцов"];
const REQUESTS: [&str; 3] = ["запрос в УК", "запроса в УК", "запросов в УК"];

/// «Доброе утро» по часам компьютера инспектора.
fn greeting() -> &'static str {
    match js_sys::Date::new_0().get_hours() {
        5..=11 => "Доброе утро",
        12..=17 => "Добрый день",
        _ => "Добрый вечер",
    }
}

/// «Сегодня 7 дел, из них 4 срочных · в работе 21 обращение · ближайший срок ответа — завтра».
fn summary(o: &Overview) -> String {
    let open: Vec<&PlanItem> = o.plan.iter().filter(|p| !p.done).collect();
    let urgent = open.iter().filter(|p| p.severity >= 3).count() as i64;
    let head = match (open.len() as i64, urgent) {
        (0, _) => "На сегодня срочных дел нет".to_string(),
        (n, 0) => format!("Сегодня {}", format::count(n, DEALS)),
        (n, u) => format!("Сегодня {}, из них {}", format::count(n, DEALS), format::count(u, URGENT)),
    };
    let work = format!("в работе {}", format::count(o.counts.mine.open, format::APPEALS));
    format!("{head} · {work} · {}", nearest_due_phrase(o.nearest_reply_due, o.today))
}

/// Срок может быть уже в прошлом или его может не быть совсем.
fn nearest_due_phrase(due: Option<NaiveDate>, today: NaiveDate) -> String {
    let Some(due) = due else { return "сроков ответа сейчас нет".into() };
    let date = format::date_words(due);
    match (due - today).num_days() {
        d if d < 0 => format!("самый ранний срок ответа вышел {date}"),
        0 => "ближайший срок ответа — сегодня".into(),
        1 => "ближайший срок ответа — завтра".into(),
        _ => format!("ближайший срок ответа — {date}"),
    }
}

/// Плашка справа в строке плана: срок, если он близко, иначе «авария».
fn chip_for(item: &PlanItem) -> Option<(&'static str, String)> {
    if item.done || item.code == "visits" {
        return None;
    }
    match item.days_left.map(i64::from) {
        Some(d) if d <= 5 => Some((due_chip_class(d), format::reply_phrase(d))),
        _ => None,
    }
}

/// Кнопка у следующего дела: что сделать и каким значком.
fn action(code: &str) -> (&'static str, &'static str) {
    match code {
        "uk_request" => ("mail", "Подготовить запрос"),
        "choose_uk" => ("search", "Выбрать УК"),
        "uk_answered" => ("circle-check", "Отметить ответ УК"),
        "knm_planned" => ("flag", "Назначить проверку"),
        "closed" => ("check", "Закрыть обращение"),
        "visits" => ("route", "Открыть маршрут"),
        _ => ("message-square-text", "Ответить заявителю"),
    }
}

fn plan_href(item: &PlanItem, today: NaiveDate, open_action: bool) -> String {
    match item.appeal_id {
        Some(id) => home_appeal(id, open_action.then_some(item.code.as_str())),
        None => routes::with_back(&routes::visit_day(today), routes::HOME),
    }
}

fn home_appeal(id: i64, action: Option<&str>) -> String {
    let mut href = routes::with_back(&routes::appeal(id), routes::HOME);
    if let Some(action) = action.and_then(|code| code.parse::<dto::NextStepCode>().ok()) {
        href.push_str(&format!("&action={action}"));
    }
    href
}

/// Строка плана. `n` — номер на карте; `next` — первое несделанное дело: раскрыто, с причиной и кнопкой.
fn plan_row(item: PlanItem, n: usize, next: bool, hl: RwSignal<Option<usize>>, today: NaiveDate) -> impl IntoView {
    let chip = chip_for(&item);
    let (icon, label) = action(&item.code);
    let hot = item.severity >= 3 && !item.done;
    let why = item.why.clone();
    view! {
        <A href=plan_href(&item, today, next) attr:class=format!(
            "todo{}{}{}",
            if item.done { " todo--done" } else { "" },
            if hot { " todo--hot" } else { "" },
            if next { " todo--next" } else { "" },
        )
            attr:data-n=n
            on:mouseenter=move |_| hl.set(Some(n))
            on:mouseleave=move |_| hl.set(None)
        >
            <span class="todo__n">{if item.done { view! { <Icon name="check" class="icon--s"/> }.into_any() } else { view! { {n} }.into_any() }}</span>
            <span class="todo__body">
                <span class="todo__what">{item.title}</span>
                <span class="todo__about">{item.about}</span>
            </span>
            {match (chip, item.code.as_str()) {
                (Some((class, text)), _) => view! { <span class=class title=item.days_left.and_then(|d| today.checked_add_signed(chrono::Duration::days(i64::from(d)))).map(format::reply_due_hint)>{text}</span> }.into_any(),
                (None, "visits") => view! { <Icon name="route" class="icon--s todo__icon"/> }.into_any(),
                _ => view! { <span></span> }.into_any(),
            }}
            {next.then(|| view! {
                <span class="todo__act">
                    {(!why.is_empty()).then(|| view! { <span class="todo__why">{why}</span> })}
                    <span class="btn btn--primary"><Icon name=icon/>{label}</span>
                </span>
            })}
        </A>
    }
}

fn week_strip(week: &[WeekDay]) -> impl IntoView + use<> {
    let max = week.iter().map(|d| d.n).max().unwrap_or(0).max(1);
    let days = week
        .iter()
        .map(|d| {
            let level = if d.n == 0 { 0 } else { ((d.n * 3 + max - 1) / max).min(3) };
            let title = format!("{}: {}", format::date_words(d.day), format::count(d.n, format::DEADLINES));
            let weekday = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"][d.day.weekday().num_days_from_monday() as usize];
            let count = if d.n > 0 { format::number(d.n) } else { "·".to_string() };
            view! {
                <A href=routes::with_back(&routes::deadline_day(d.day), routes::HOME) attr:class="wk" attr:data-l=level attr:title=title.clone() attr:aria-label=title>
                    <span>{weekday}</span>
                    <b>{count}</b>
                </A>
            }
        })
        .collect_view();
    view! {
        <div class="plan__foot">
            <span class="plan__foot-label">"Неделя"</span>
            {days}
            <A href=routes::DEADLINES attr:class="plan__more">"Сроки →"</A>
        </div>
    }
}

fn plan_card(o: &Overview, hl: RwSignal<Option<usize>>) -> impl IntoView + use<> {
    let done = o.plan.iter().filter(|p| p.done).count();
    let total = o.plan.len();
    let first_open = o.plan.iter().position(|p| !p.done);
    let rows = o
        .plan
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, item)| plan_row(item, i + 1, Some(i) == first_open, hl, o.today))
        .collect_view();
    let rest = o.plan_rest;
    let pct = if total > 0 { done as f64 / total as f64 * 100.0 } else { 0.0 };
    view! {
        <section class="card plan" aria-label="План на сегодня">
            <div class="plan__head">
                <h2 class="plan__title">"План на сегодня"</h2>
                {(total > 0).then(|| view! {
                    <div class="plan__progress">
                        {format!("{done} из {total}")}
                        <span class="plan__bar"><i style=format!("width:{pct:.0}%")></i></span>
                    </div>
                })}
            </div>
            {if total == 0 {
                view! { <EmptyState>"Срочных дел на сегодня нет: очередь — в разделе «Обращения»."</EmptyState> }.into_any()
            } else {
                view! { <div class="plan__rows">{rows}</div> }.into_any()
            }}
            {(rest > 0).then(|| view! {
                <div class="plan__rest">
                    <Icon name="circle-check" class="icon--s"/>
                    {format!("Ещё {} сегодня не горят", format::count(rest, format::APPEALS))}
                    <A href=routes::APPEALS attr:class="plan__more">"Вся очередь →"</A>
                </div>
            })}
            {week_strip(&o.week)}
        </section>
    }
}

fn since_row(s: Option<&Since>) -> impl IntoView + use<> {
    let Some(s) = s.cloned() else { return view! { <span></span> }.into_any() };
    let quiet = s.new_appeals == 0 && s.uk_answers == 0 && s.assigned == 0 && s.closed == 0;
    view! {
        <div class="since" aria-label="За вчера и сегодня">
            <span class="since__label">"За вчера и сегодня"</span>
            {quiet.then(|| view! { <span class="since__quiet">"новых обращений, ответов УК и передач нет"</span> })}
            {(s.new_appeals > 0).then(|| view! {
                <A href=routes::APPEALS attr:class="since__item">
                    <b>"+"{format::number(s.new_appeals)}</b>{format!(" {}", format::plural(s.new_appeals, NEW))}
                    {(s.new_urgent > 0).then(|| view! { <span class="chip chip--critical">{format::count(s.new_urgent, URGENT)}</span> })}
                </A>
            })}
            {(s.uk_answers > 0).then(|| view! {
                <A href=routes::APPEALS attr:class="since__item"><b>{format::number(s.uk_answers)}</b>{format!(" {} отмечено", format::plural(s.uk_answers, UK_ANSWERS))}</A>
            })}
            {(s.assigned > 0).then(|| view! {
                <A href=routes::APPEALS attr:class="since__item"><b>{format::number(s.assigned)}</b>" передали вам"</A>
            })}
            {(s.closed > 0).then(|| view! {
                <span class="since__item since__item--good"><b>{format::number(s.closed)}</b>" закрыто"</span>
            })}
        </div>
    }
    .into_any()
}

fn result_tile(r: Option<&WeekResult>) -> impl IntoView + use<> {
    let r = r.cloned();
    let (big, small, text, pct) = match r {
        Some(r) if r.uk_answered > 0 => (
            format!("{} из {}", r.uk_fixed, r.uk_answered),
            "устранили сами".to_string(),
            "УК исправили после ваших запросов — без выезда на проверку".to_string(),
            Some(r.uk_fixed as f64 / r.uk_answered as f64 * 100.0),
        ),
        Some(r) if r.uk_requests > 0 => (
            format::number(r.uk_requests),
            format::plural(r.uk_requests, REQUESTS).to_string(),
            "Когда УК ответят, здесь будет видно, сколько нарушений устранено без выезда".to_string(),
            None,
        ),
        _ => (
            "—".to_string(),
            "пока нет".to_string(),
            "Здесь будет видно, сколько нарушений УК устранили после ваших запросов — без выезда".to_string(),
            None,
        ),
    };
    view! {
        <section class="card tile">
            <div class="tile__label"><Icon name="trending-up" class="icon--s"/>"Итог недели"</div>
            <div class="tile__big">{big}<small>{small}</small></div>
            {pct.map(|p| view! { <div class="tile__bar"><i style=format!("width:{p:.0}%")></i></div> })}
            <div class="tile__text">{text}</div>
        </section>
    }
}

/// «Одним письмом»: несколько обращений на одну УК. Кнопка собирает общий запрос, его можно открыть в почте
/// или скопировать, а отправку отметить сразу во всех обращениях группы.
#[component]
fn BatchTile(batch: Option<Batch>) -> impl IntoView {
    let Some(b) = batch else {
        return view! {
            <section class="card tile">
                <div class="tile__label"><Icon name="shuffle" class="icon--s"/>"Одним письмом"</div>
                <div class="tile__big">"—"<small>"совпадений нет"</small></div>
                <div class="tile__text">"Если у вас несколько обращений без запроса на одну УК, они появятся здесь"</div>
            </section>
        }
        .into_any();
    };
    let app = use_app();
    let n = b.appeal_ids.len() as i64;
    let company = format::company_short(&b.title);
    let places = b.addresses.iter().map(|a| format::address_short(a)).collect::<Vec<_>>().join(", ");
    let ids = StoredValue::new(b.appeal_ids.clone());
    let open = RwSignal::new(false);
    let letter = RwSignal::new(None::<LetterDraft>);
    let load_error = RwSignal::new(None::<String>);
    let copied = RwSignal::new(None::<&'static str>);
    let save = Mutation::new();

    let start = move |_| {
        open.set(true);
        letter.set(None);
        load_error.set(None);
        copied.set(None);
        let body = BatchDraftBody { appeal_ids: ids.get_value() };
        leptos::task::spawn_local(async move {
            match api::post::<LetterDraft, _>("/api/letters/batch", &body).await {
                Ok(l) => {
                    letter.try_set(Some(l));
                }
                Err(e) => {
                    load_error.try_set(Some(e.message));
                }
            }
        });
    };
    let copy = move || {
        let text = letter.get_untracked().map(|l| l.body).unwrap_or_default();
        leptos::task::spawn_local(async move {
            let ok = copy_to_clipboard(&text).await;
            copied.try_set(Some(if ok { "Текст скопирован — вставьте его в письмо" } else { "Буфер обмена недоступен: выделите текст и нажмите Ctrl+C" }));
        });
    };
    let mailto = move || {
        let l = letter.get().unwrap_or_else(|| LetterDraft {
            kind: dto::DraftKind::UkRequest,
            to_name: String::new(),
            to_email: String::new(),
            subject: String::new(),
            body: String::new(),
            due_date: None,
            apartment_included: false,
            check: Vec::new(),
            to_inn: None,
        });
        format!(
            "mailto:{}?subject={}",
            String::from(js_sys::encode_uri(l.to_email.trim())),
            String::from(js_sys::encode_uri_component(&l.subject))
        )
    };
    let send = move |_| {
        let Some(l) = letter.get_untracked() else { return };
        let author = app.inspector.get_untracked();
        let list = ids.get_value();
        let count = list.len() as i64;
        save.run(
            async move {
                for id in &list {
                    let payload = serde_json::json!({
                        "body": l.body, "to_email": l.to_email, "to_name": l.to_name, "uk_inn": l.to_inn, "batch": list,
                    });
                    let event = NewEventBody { r#type: EventType::UkRequestSent, payload, author: Some(author) };
                    api::post::<serde_json::Value, _>(&format!("/api/appeals/{id}/events"), &event).await?;
                }
                Ok(())
            },
            move |()| {
                save.toaster.show(format!("Общий запрос отмечен отправленным в {}", format::count(count, format::APPEALS)));
                open.set(false);
            },
        );
    };

    let title = Signal::derive(move || format!("Общий запрос в {company}"));
    let footer = move || {
        view! {
            <span class="modal__note" aria-live="polite">
                {move || save.error.get().or_else(|| copied.get().map(str::to_string)).unwrap_or_else(|| "Письмо уходит из вашей почты: здесь только отметка об отправке".to_string())}
            </span>
            <a class="btn" href=mailto on:click=move |_| copy()><Icon name="mail"/>"Открыть в почте"</a>
            <button class="btn" disabled=move || letter.with(Option::is_none) on:click=move |_| copy()><Icon name="copy"/>"Скопировать текст"</button>
            <button class="btn btn--primary" disabled=move || letter.with(Option::is_none) || save.busy.get() on:click=send>
                {move || if save.busy.get() { "Сохраняем…".to_string() } else { format!("Отметить отправленным в {}", format::count(n, format::APPEALS)) }}
            </button>
        }
    };

    view! {
        <section class="card tile">
            <div class="tile__label"><Icon name="shuffle" class="icon--s"/>"Одним письмом"</div>
            <div class="tile__big">{format::number(n)}<small>{format!("{} на {}", format::plural(n, format::APPEALS), format::company_short(&b.title))}</small></div>
            <div class="tile__text">{format!("{places}: хватит одного запроса")}</div>
            <button class="btn btn--s tile__btn" on:click=start><Icon name="mail"/>"Собрать общий запрос"</button>
        </section>
        <Modal open=open title=title wide=true footer=footer>
            {move || match (letter.get(), load_error.get()) {
                (_, Some(e)) => view! { <ErrorBox message=e/> }.into_any(),
                (None, None) => view! { <Loading text="Собираю письмо…"/> }.into_any(),
                (Some(l), None) => view! {
                    <div class="batch">
                        <div class="batch__to">
                            <span class="field__label">"Кому"</span>
                            <span>{l.to_name.clone()}{(!l.to_email.is_empty()).then(|| format!(" · {}", l.to_email))}</span>
                            {l.to_email.is_empty().then(|| view! { <span class="field__hint">"Почты компании нет в справочнике: адрес впишите в почте сами"</span> })}
                        </div>
                        <div class="batch__to"><span class="field__label">"Тема"</span><span>{l.subject.clone()}</span></div>
                        <textarea class="textarea batch__body" readonly rows="16">{l.body.clone()}</textarea>
                        {(!l.check.is_empty()).then(|| view! { <span class="field__hint">{format!("Проверьте текст: {}", l.check.join(", "))}</span> })}
                    </div>
                }.into_any(),
            }}
        </Modal>
    }
    .into_any()
}

fn hot_tile(h: Option<&HotHouse>) -> impl IntoView + use<> {
    let body = match h.cloned() {
        Some(h) => view! {
            <div class="tile__big">{format::number(h.applicants_90d)}<small>{format!("{}, один дом", format::plural(h.applicants_90d, RESIDENTS))}</small></div>
            <div class="tile__text">{format!(
                "{}: {} за 90 дней — похоже на системную проблему",
                format::address_short(&h.address),
                format::count(h.appeals_90d, format::APPEALS)
            )}</div>
            <A href=routes::with_back(&routes::house(h.house_id), routes::HOME) attr:class="tile__link">"Открыть дом →"</A>
        }
        .into_any(),
        None => view! { <div class="tile__text">"Домов, где жалуются многие жильцы, за 90 дней нет"</div> }.into_any(),
    };
    view! {
        <section class="card tile">
            <div class="tile__label"><Icon name="triangle-alert" class="icon--s"/>"Заметить раньше"</div>
            {body}
        </section>
    }
}

/// Что нарисовать на карте: точки обращений (у дел из плана — номер) и кольца горячих домов.
fn scene_of(o: &Overview) -> Scene {
    let points = o
        .map
        .iter()
        .map(|p| {
            let at = o.plan.iter().position(|i| i.appeal_id == Some(p.appeal_id));
            let plan = at.map(|i| &o.plan[i]);
            let days = i64::from(p.days_left);
            Dot {
                id: p.appeal_id,
                lat: p.lat,
                lon: p.lon,
                severity: p.severity,
                n: at.map(|i| i + 1),
                done: plan.is_some_and(|i| i.done),
                title: if p.label.is_empty() { format!("Обращение № {}", p.appeal_id) } else { p.label.clone() },
                address: p.address.as_deref().map(format::address_short).unwrap_or_else(|| "адрес не указан".into()),
                due: format::reply_phrase(days),
                due_hint: o.today.checked_add_signed(chrono::Duration::days(days)).map(format::reply_due_hint).unwrap_or_default(),
                due_class: due_chip_class(days).to_string(),
                href: routes::with_back(&routes::appeal(p.appeal_id), &format!("/?map_point={}", p.appeal_id)),
                step: plan.map(|i| i.title.clone()).unwrap_or_default(),
                action: plan.filter(|i| !i.done).map(|i| action(&i.code).1.to_string()).unwrap_or_default(),
            }
        })
        .collect();
    let signals = o
        .hot_houses
        .iter()
        .filter_map(|h| o.hot_points.iter().find(|p| p.house_id == h.house_id).map(|p| (h, p)))
        .enumerate()
        .map(|(i, (h, p))| {
            let address = format::address_short(&h.address);
            let uk = h.uk_name.as_deref().map(|n| format!(" · {}", format::company_short(n))).unwrap_or_default();
            Ring {
                id: h.house_id,
                lat: p.lat,
                lon: p.lon,
                label: format!("{address} · {}", format::count(h.applicants_90d, RESIDENTS)),
                show: i == 0,
                title: address,
                text: format!(
                    "{} за 90 дней жаловались {} разных {}{uk}",
                    format::count(h.appeals_90d, format::APPEALS),
                    format::number(h.applicants_90d),
                    format::plural(h.applicants_90d, ["жилец", "жильца", "жильцов"]),
                ),
                href: routes::with_back(&routes::house(h.house_id), &format!("/?map_house={}", h.house_id)),
            }
        })
        .collect();
    Scene { points, signals }
}

/// Кнопка легенды: нажатие прячет или показывает этот вид меток.
fn legend_button(filter: RwSignal<Filter>, class: &'static str, label: &'static str, pick: fn(&mut Filter) -> &mut bool) -> impl IntoView {
    let on = move || {
        let mut f = filter.get();
        *pick(&mut f)
    };
    view! {
        <button class="mapcard__chip" class:is-off=move || !on() aria-pressed=move || on().to_string()
            title="Показать или скрыть на карте"
            on:click=move |_| filter.update(|f| { let v = pick(f); *v = !*v; })>
            <i class=class></i>{label}
        </button>
    }
}

#[component]
pub fn HomePage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Мой день")]);
    let overview: Day = use_query(
        move || app.inspector.get(),
        |id| async move { api::get_with::<Overview, _>("/api/overview", &OverviewQuery { assignee: id }).await.map(|o| (id, o)) },
    );
    let stale = move || overview.data.with(|d| d.as_ref().is_some_and(|(id, _)| *id != app.inspector.get()));
    let hl = RwSignal::new(None::<usize>);
    let filter = RwSignal::new(Filter::default());
    let all = RwSignal::new(false);
    let query = leptos_router::hooks::use_query_map();
    let restored_map = StoredValue::new(false);
    Effect::new(move |_| {
        let returning = query.with(|q| q.get_str("map_point").is_some() || q.get_str("map_house").is_some());
        if !returning || restored_map.get_value() { return; }
        restored_map.set_value(true);
        if let Some(saved) = window().session_storage().ok().flatten() {
            if let Some(value) = saved.get_item("inspector:home:filter").ok().flatten().and_then(|s| serde_json::from_str::<Filter>(&s).ok()) {
                filter.set(value);
            }
            all.set(saved.get_item("inspector:home:all").ok().flatten().as_deref() == Some("true"));
        }
    });
    let scene = Memo::new(move |_| day(overview, scene_of).unwrap_or_default());
    let map_note = move || {
        let s = scene.get();
        let out = map::outside(&s);
        let shown = s.points.len() - out;
        if all.get() || out == 0 {
            format!("{} на карте", format::count(s.points.len() as i64, format::APPEALS))
        } else {
            format!("{} на карте · ещё {} за городом", format::count(shown as i64, format::APPEALS), out)
        }
    };
    let has_outside = move || scene.with(|s| map::outside(s) > 0);

    view! {
        <main class="page home">
            <div class="hello">
                <div>
                    <h1 class="hello__title">{move || format!("{}, {}", greeting(), app.inspector_name(app.inspector.get()))}</h1>
                    <p class="hello__sub">{move || day(overview, summary).unwrap_or_else(|| "Загружаю план на сегодня…".to_string())}</p>
                </div>
                <span class="spacer"></span>
                <button class="btn" on:click=move |_| app.import_open.set(true)><Icon name="upload"/>"Загрузить выгрузку"</button>
                <button class="btn btn--primary" on:click=move |_| app.new_appeal_open.set(true)><Icon name="plus"/>"Новое обращение"</button>
            </div>

            {move || overview.error.get().map(|e| {
                let message = if overview.data.with(Option::is_some) { format!("{} Ниже — то, что загрузилось раньше.", sentence(&e.message)) } else { e.message };
                view! {
                    <div class="home__error">
                        <ErrorBox message=message/>
                        <button class="btn" disabled=move || overview.loading.get() on:click=move |_| overview.refetch()>"Повторить"</button>
                    </div>
                }
            })}

            <Show when=move || overview.data.with(Option::is_some) fallback=move || overview.error.with(Option::is_none).then(|| view! { <Loading/> })>
                <div class:is-stale=stale>
                    {move || day(overview, |o| since_row(o.since.as_ref()))}
                    <div class="home__grid">
                        {move || day(overview, |o| plan_card(o, hl))}
                        <div class="home__right">
                            <section class="card mapcard" aria-label="Карта">
                                <HomeMap scene=scene hl=hl filter=filter all=all/>
                                <div class="mapcard__head">
                                    <div class="mapcard__title">
                                        <b>"Мои обращения на карте"</b><span>{map_note}</span>
                                        <Show when=has_outside>
                                            <button class="mapcard__all" on:click=move |_| all.update(|a| *a = !*a)>
                                                {move || if all.get() { "Только город" } else { "Показать всё" }}
                                            </button>
                                        </Show>
                                    </div>
                                    <div class="mapcard__legend" role="group" aria-label="Что показывать на карте">
                                        {legend_button(filter, "l-crit", "авария", |f| &mut f.crit)}
                                        {legend_button(filter, "l-ser", "нет услуги", |f| &mut f.ser)}
                                        {legend_button(filter, "l-calm", "остальное", |f| &mut f.calm)}
                                        {legend_button(filter, "l-sig", "жалуются многие", |f| &mut f.sig)}
                                    </div>
                                </div>
                            </section>
                            <div class="tiles">
                                {move || day(overview, |o| result_tile(o.result.as_ref()))}
                                {move || day(overview, |o| view! { <BatchTile batch=o.batches.first().cloned()/> })}
                                {move || day(overview, |o| hot_tile(o.hot_houses.first()))}
                            </div>
                        </div>
                    </div>
                </div>
            </Show>
        </main>
    }
}

/// Текст ошибки с точкой в конце, чтобы после него можно было продолжить фразой.
fn sentence(text: &str) -> String {
    let text = text.trim_end();
    if text.ends_with(['.', '!', '?', '…']) { text.to_string() } else { format!("{text}.") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
    }

    fn item(severity: u8, days_left: Option<i32>) -> PlanItem {
        PlanItem {
            code: "uk_request".into(),
            title: String::new(),
            about: String::new(),
            why: String::new(),
            appeal_id: Some(1),
            severity,
            days_left,
            done: false,
        }
    }

    #[test]
    fn chips() {
        assert_eq!(chip_for(&item(1, Some(-2))).map(|c| c.1), Some("ответ · просрочено на 2 дн.".to_string()));
        assert_eq!(chip_for(&item(1, Some(1))).map(|c| c.1), Some("ответ · завтра".to_string()));
        assert_eq!(chip_for(&item(3, Some(12))), None);
        assert_eq!(chip_for(&item(1, Some(4))).map(|c| c.1), Some("ответ · через 4 дн.".to_string()));
        assert_eq!(chip_for(&item(1, Some(20))), None);
        let mut done = item(3, Some(0));
        done.done = true;
        assert_eq!(chip_for(&done), None);
    }

    #[test]
    fn nearest_reply_due() {
        assert_eq!(nearest_due_phrase(None, date(17)), "сроков ответа сейчас нет");
        assert_eq!(nearest_due_phrase(Some(date(18)), date(17)), "ближайший срок ответа — завтра");
        assert_eq!(nearest_due_phrase(Some(date(20)), date(17)), "ближайший срок ответа — 20 ноября");
    }
}
