//! Единый календарь сроков специалиста или отдела.
use chrono::{Datelike, Days, NaiveDate};
use dto::{DeadlineItem, DeadlineKind, DeadlinesQuery, DeadlinesResponse};
use inspector_web_ui::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::query_signal_with_options;

const KINDS: [(DeadlineKind, &str, &str); 7] = [
    (DeadlineKind::CitizenReply, "reply", "Ответ заявителю"),
    (DeadlineKind::UkAnswer, "uk", "Ответ УК"),
    (DeadlineKind::OrganizeInspection, "organize", "Организовать проверку"),
    (DeadlineKind::Knm, "knm", "Контрольное мероприятие"),
    (
        DeadlineKind::PrescriptionDeadline,
        "prescription",
        "Срок предписания",
    ),
    (
        DeadlineKind::PrescriptionCheck,
        "check",
        "Проверка предписания",
    ),
    (DeadlineKind::Unknown, "other", "Другой срок"),
];
/// Групповой фильтр сохранён из списка сроков; легенда позволяет скрывать виды отдельно.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter { All, Reply, Uk, Knm, Prescription }
const FILTERS: [(Filter, &str, &str); 5] = [
    (Filter::All, "", "Все сроки"),
    (Filter::Reply, "reply", "Ответы заявителям"),
    (Filter::Uk, "uk", "Ответы УК"),
    (Filter::Knm, "inspection", "Проверки по обращениям"),
    (Filter::Prescription, "prescription", "Предписания"),
];
impl Filter {
    fn from_key(key: &str) -> Self {
        FILTERS.iter().find(|(_, k, _)| *k == key).map_or(Self::All, |(f, _, _)| *f)
    }
    fn takes(self, kind: DeadlineKind) -> bool {
        match self {
            Self::All => true,
            Self::Reply => kind == DeadlineKind::CitizenReply,
            Self::Uk => kind == DeadlineKind::UkAnswer,
            Self::Knm => matches!(kind, DeadlineKind::OrganizeInspection | DeadlineKind::Knm),
            Self::Prescription => matches!(kind, DeadlineKind::PrescriptionDeadline | DeadlineKind::PrescriptionCheck),
        }
    }
}
fn kind_key(kind: DeadlineKind) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, key, _)| *key)
        .unwrap_or("other")
}
fn visible(hidden: &str, kind: DeadlineKind) -> bool {
    !hidden.split(',').any(|key| key == kind_key(kind))
}
fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap()
}
fn shift_month(date: NaiveDate, n: i32) -> NaiveDate {
    let index = date.year() * 12 + date.month0() as i32 + n;
    NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
        .unwrap_or(date)
}

/// «19 ноября, четверг»
fn day_title(d: NaiveDate) -> String {
    format!("{}, {}", format::date_words(d), format::weekday(d))
}

/// Краткое имя срока и полная подпись для подсказки.
fn due_label(kind: DeadlineKind) -> &'static str {
    match kind {
        DeadlineKind::CitizenReply => "ответ",
        DeadlineKind::OrganizeInspection => "проверка",
        DeadlineKind::UkAnswer => "ответ УК",
        DeadlineKind::Knm => "КНМ",
        DeadlineKind::PrescriptionDeadline => "предписание",
        DeadlineKind::Unknown => "срок",
        DeadlineKind::PrescriptionCheck => "проверка предписания",
    }
}
fn due_hint(item: &DeadlineItem) -> String {
    format!("{} до {} ({})", item.kind.label(), format::date_words(item.date), format::days_left_short(i64::from(item.days)))
}

/// Значок, подпись и формы слова для свёрнутой группы: «6 проверок предписаний».
fn kind_view(kind: DeadlineKind) -> (&'static str, &'static str, [&'static str; 3]) {
    match kind {
        DeadlineKind::CitizenReply => (
            "message-square-text",
            "ответ заявителю",
            ["ответ заявителю", "ответа заявителям", "ответов заявителям"],
        ),
        DeadlineKind::UkAnswer => ("mail", "ответ УК", ["ответ УК", "ответа УК", "ответов УК"]),
        DeadlineKind::OrganizeInspection => (
            "calendar",
            "организовать проверку",
            [
                "срок организации проверки",
                "срока организации проверки",
                "сроков организации проверки",
            ],
        ),
        DeadlineKind::Knm => (
            "flag",
            "проверка",
            [
                "проверка по обращению",
                "проверки по обращениям",
                "проверок по обращениям",
            ],
        ),
        DeadlineKind::PrescriptionDeadline => (
            "file-text",
            "срок предписания",
            [
                "срок предписания",
                "срока предписаний",
                "сроков предписаний",
            ],
        ),
        DeadlineKind::Unknown => (
            "calendar-clock",
            "другой срок",
            ["другой срок", "других срока", "других сроков"],
        ),
        DeadlineKind::PrescriptionCheck => (
            "map-pinned",
            "проверка предписания",
            [
                "проверка предписания",
                "проверки предписаний",
                "проверок предписаний",
            ],
        ),
    }
}

/// Адрес без вида улицы: «ул. Земельная, д. 4А» → «Земельная 4А». Для перечня адресов в свёрнутой группе.
fn street_short(address: &str) -> String {
    let mut s = address.trim();
    for prefix in [
        "ул.",
        "пр-кт.",
        "пр-кт",
        "Пр-кт.",
        "пр-т",
        "просп.",
        "пер.",
        "пл.",
        "б-р",
        "ш.",
        "наб.",
        "мкр.",
    ] {
        if let Some(rest) = s.strip_prefix(prefix)
            && rest.starts_with(' ')
        {
            s = rest.trim_start();
            break;
        }
    }
    s.replace(", д. ", " ")
}

/// Строка срока в одну линию: ведёт в обращение, а срок по предписанию — в дом.
/// `short` — строка внутри свёрнутой группы: адрес короче, вид срока уже назван в заголовке группы.
fn deadline_row(
    app: App,
    item: DeadlineItem,
    with_owner: bool,
    short: bool,
    back: &str,
) -> impl IntoView + use<> {
    let (icon, kind, _) = kind_view(item.kind);
    let days = i64::from(item.days);
    let href = item
        .appeal_id
        .map(routes::appeal)
        .or(item.house_id.map(routes::house))
        .map(|href| routes::with_back(&href, back));
    let owner = if with_owner {
        item.assignee.map(|id| app.inspector_name(id))
    } else {
        None
    };
    let demo = item.demo == Some(true);
    let reference = match (item.appeal_id, item.prescription_id.clone()) {
        // предписание, выданное из обращения: номер и обращение, из которого оно выдано
        (Some(id), Some(number)) => Some(view! { " · предписание "{number}" · обращение №\u{a0}"{id} }.into_any()),
        (Some(id), None) => Some(view! { " · обращение №\u{a0}"{id} }.into_any()),
        (None, Some(number)) => Some(view! { " · предписание "{number}{demo.then(|| view! { <DemoTag/> })} }.into_any()),
        _ => None,
    };
    let address = match item.address.as_deref() {
        Some(a) if !a.is_empty() => {
            if short {
                street_short(a)
            } else {
                a.to_string()
            }
        }
        _ => "адрес не указан".to_string(),
    };
    let linked = href.is_some();
    let body = view! {
        <span class="kind">
            <Icon name=icon/>{kind}
        </span>
        <span class="drow__main">
            <b>{address}</b>
            <span>{item.title.clone().map(|t| format!(" · {t}"))}{reference}</span>
        </span>
        {match owner {
            Some(name) => view! { <span class="drow__who" title="Специалист">{name}</span> }.into_any(),
            None => view! { <span></span> }.into_any(),
        }}
        <span class=due_chip_class(days) title=due_hint(&item)>{format::due_phrase(due_label(item.kind), days)}</span>
        {if linked { view! { <Icon name="chevron-right" class="icon--s drow__chev"/> }.into_any() } else { view! { <span></span> }.into_any() }}
    };
    match href {
        Some(href) => view! { <A href=href attr:class="drow">{body}</A> }.into_any(),
        None => view! { <div class="drow">{body}</div> }.into_any(),
    }
}

const MONTHS: [&str; 12] = [
    "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
];
const MONTHS_SHORT: [&str; 12] = [
    "янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек.",
];
const WEEKDAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

/// Режим календаря: месяц и неделя — сетка, список — сроки по датам.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Month, Week, List }
const MODES: [(Mode, &str, &str); 3] = [(Mode::Month, "month", "Месяц"), (Mode::Week, "week", "Неделя"), (Mode::List, "list", "Список")];
impl Mode {
    fn from_key(key: &str) -> Self {
        MODES.iter().find(|(_, k, _)| *k == key).map_or(Self::Month, |(m, _, _)| *m)
    }
    fn key(self) -> &'static str {
        MODES.iter().find(|(m, _, _)| *m == self).map_or("month", |(_, k, _)| *k)
    }
}

fn week_start(date: NaiveDate) -> NaiveDate {
    date - Days::new(u64::from(date.weekday().num_days_from_monday()))
}
/// «30 нояб. – 6 дек. 2026», внутри одного месяца — «7 – 13 дек. 2026».
fn week_title(start: NaiveDate) -> String {
    let end = start + Days::new(6);
    let month = |d: NaiveDate| MONTHS_SHORT[d.month0() as usize];
    if start.year() != end.year() {
        format!("{} {} {} – {} {} {}", start.day(), month(start), start.year(), end.day(), month(end), end.year())
    } else if start.month() != end.month() {
        format!("{} {} – {} {} {}", start.day(), month(start), end.day(), month(end), end.year())
    } else {
        format!("{} – {} {} {}", start.day(), end.day(), month(end), end.year())
    }
}
fn month_title(first: NaiveDate) -> String {
    format!("{} {}", MONTHS[first.month0() as usize], first.year())
}
/// Адрес сокращённо, если он есть.
fn short_address(item: &DeadlineItem) -> String {
    match item.address.as_deref() {
        Some(a) if !a.is_empty() => street_short(a),
        _ => "адрес не указан".to_string(),
    }
}

/// Срок для боковой панели дня и колонки недели: цветная полоса вида, адрес, суть и срок.
fn cal_item(app: App, item: DeadlineItem, with_owner: bool, back: &str) -> impl IntoView + use<> {
    let (icon, kind, _) = kind_view(item.kind);
    let days = i64::from(item.days);
    let href = item
        .appeal_id
        .map(routes::appeal)
        .or(item.house_id.map(routes::house))
        .map(|href| routes::with_back(&href, back));
    let owner = if with_owner { item.assignee.map(|id| app.inspector_name(id)) } else { None };
    let address = match item.address.as_deref() {
        Some(a) if !a.is_empty() => a.to_string(),
        _ => "адрес не указан".to_string(),
    };
    let reference = match (item.appeal_id, item.prescription_id.clone()) {
        (Some(id), Some(number)) => Some(format!("предписание {number} · обращение №\u{a0}{id}")),
        (Some(id), None) => Some(format!("обращение №\u{a0}{id}")),
        (None, Some(number)) => Some(format!("предписание {number}")),
        _ => None,
    };
    let sub = [item.title.clone(), reference].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let class = format!("citem ck--{}", kind_key(item.kind));
    let body = view! {
        <span class="citem__top">
            <span class="kind"><Icon name=icon class="icon--s"/>{kind}</span>
            <span class=due_chip_class(days) title=due_hint(&item)>{format::due_phrase(due_label(item.kind), days)}</span>
        </span>
        <b class="citem__addr">{address}</b>
        {(!sub.is_empty()).then(|| view! { <span class="citem__sub">{sub}</span> })}
        {owner.map(|name| view! { <span class="drow__who" title="Специалист">{name}</span> })}
    };
    match href {
        Some(href) => view! { <A href=href attr:class=class>{body}</A> }.into_any(),
        None => view! { <div class=class>{body}</div> }.into_any(),
    }
}

#[component]
pub fn DeadlinesPage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Календарь")]);
    let stay = || NavigateOptions {
        replace: true,
        scroll: false,
        ..Default::default()
    };
    let (month, set_month) = query_signal_with_options::<NaiveDate>("month", stay());
    let (week, set_week) = query_signal_with_options::<NaiveDate>("week", stay());
    let (day, set_day) = query_signal_with_options::<NaiveDate>("day", stay());
    let (mode_key, set_mode_key) = query_signal_with_options::<String>("view", stay());
    let (hidden, set_hidden) = query_signal_with_options::<String>("hidden", stay());
    let (kind, set_kind) = query_signal_with_options::<String>("kind", stay());
    let (inspector, set_inspector) = query_signal_with_options::<i32>("inspector", stay());
    let here = routes::here();
    let manager = app.role() == Some(dto::Role::Manager);
    let mode = Memo::new(move |_| Mode::from_key(&mode_key.get().unwrap_or_default()));
    let current_month = Memo::new(move |_| {
        month
            .get()
            .or_else(|| day.get())
            .or_else(|| app.today())
            .map(month_start)
    });
    let current_week = Memo::new(move |_| {
        week.get()
            .or_else(|| day.get())
            .or_else(|| app.today())
            .map(week_start)
    });
    // Что показываем: сетка месяца — с недостающими днями соседних месяцев, неделя — семь дней, список — месяц.
    let range = Memo::new(move |_| {
        let first = current_month.get()?;
        let last = shift_month(first, 1) - Days::new(1);
        Some(match mode.get() {
            Mode::Month => (week_start(first), week_start(last) + Days::new(6)),
            Mode::Week => {
                let start = current_week.get()?;
                (start, start + Days::new(6))
            }
            Mode::List => (first, last),
        })
    });
    let deadlines = use_query(
        move || {
            (
                range.get(),
                if manager {
                    inspector.get().filter(|id| *id > 0)
                } else {
                    Some(app.inspector.get())
                },
            )
        },
        |(range, assignee)| async move {
            let Some((from, until)) = range else { return Ok(None) };
            let query = DeadlinesQuery {
                days: None,
                from: Some(from),
                until: Some(until),
                assignee,
                limit: None,
            };
            api::get_with::<DeadlinesResponse, _>("/api/deadlines", &query)
                .await
                .map(Some)
        },
    );

    let go_today = move |_| {
        let Some(today) = app.today() else { return };
        set_month.set(Some(month_start(today)));
        set_week.set(Some(week_start(today)));
        set_day.set(Some(today));
    };
    let step = move |n: i32| {
        if mode.get_untracked() == Mode::Week {
            let start = current_week.get_untracked().unwrap_or_default();
            set_week.set(Some(if n < 0 { start - Days::new(7) } else { start + Days::new(7) }));
            set_month.set(None);
        } else if let Some(first) = current_month.get_untracked() {
            set_month.set(Some(shift_month(first, n)));
            set_day.set(None);
        }
    };
    // Переключение режима сохраняет, куда пользователь «смотрит»: выбранный день, сегодня или начало месяца.
    let switch = move |next: Mode| {
        let current = mode.get_untracked();
        if current == next { return; }
        let today = app.today();
        if next == Mode::Week {
            let first = current_month.get_untracked();
            let in_month = |d: NaiveDate| first.is_some_and(|f| month_start(d) == f);
            let anchor = day.get_untracked().filter(|d| in_month(*d))
                .or(today.filter(|d| in_month(*d)))
                .or(first);
            set_week.set(anchor.map(week_start));
        } else if current == Mode::Week {
            // месяц недели считаем по четвергу — так, как считают номер недели
            set_month.set(current_week.get_untracked().map(|w| month_start(w + Days::new(3))));
        }
        set_mode_key.set((next != Mode::Month).then(|| next.key().to_string()));
    };

    view! {
        <main class="page page--cal">
            <div class="cal-bar">
                <div class="cal-bar__nav">
                    <button class="iconbtn cal-bar__arrow" aria-label="Назад" on:click=move |_| step(-1)><Icon name="chevron-left"/></button>
                    <button class="iconbtn cal-bar__arrow" aria-label="Вперёд" on:click=move |_| step(1)><Icon name="chevron-right"/></button>
                    <button class="btn cal-bar__today" on:click=go_today>"Сегодня"</button>
                    <h1 class="cal-bar__title" aria-live="polite">{move || match (mode.get(), current_month.get(), current_week.get()) {
                        (Mode::Week, _, Some(start)) => week_title(start),
                        (_, Some(first), _) => month_title(first),
                        _ => "Календарь".to_string(),
                    }}</h1>
                </div>
                <span class="spacer"></span>
                {manager.then(|| view! {
                    <label class="cal-bar__who">"Инспектор "
                        <select aria-label="Инспектор" prop:value=move || inspector.get().unwrap_or(0).to_string()
                            on:change=move |e| set_inspector.set(event_target_value(&e).parse::<i32>().ok().filter(|id| *id > 0))>
                            <option value="0">"Все"</option>
                            {move || {
                                let mut people = app.meta.data.with(|m| m.as_ref().map(|m| m.inspectors.clone()).unwrap_or_default());
                                people.sort_by_key(|a| a.name.to_lowercase());
                                people.into_iter().map(|person| { let id = person.id; view! { <option value=id.to_string() selected=move || inspector.get() == Some(id)>{person.name}</option> } }).collect_view()
                            }}
                        </select>
                    </label>
                })}
                <div class="segmented cal-bar__modes" role="group" aria-label="Режим календаря">
                    {MODES.iter().map(|&(m, _, label)| view! {
                        <button aria-pressed=move || (mode.get() == m).to_string() on:click=move |_| switch(m)>{label}</button>
                    }).collect_view()}
                </div>
            </div>
            <div class="cal-filters">
                <div class="kinds calendar-filters" role="group" aria-label="Фильтр сроков">
                    {FILTERS.iter().map(|&(filter, key, label)| view! {
                        <button aria-pressed=move || (Filter::from_key(&kind.get().unwrap_or_default()) == filter).to_string()
                            on:click=move |_| set_kind.set((!key.is_empty()).then(|| key.to_string()))>{label}</button>
                    }).collect_view()}
                </div>
                <div class="kinds calendar-legend" role="group" aria-label="Виды сроков">
                    {KINDS.iter().map(|&(_, key, label)| view! {
                        <button aria-pressed=move || (!hidden.get().unwrap_or_default().split(',').any(|x| x == key)).to_string()
                            on:click=move |_| {
                                let state = hidden.get_untracked().unwrap_or_default();
                                let mut keys: Vec<&str> = state.split(',').filter(|x| !x.is_empty()).collect();
                                if keys.contains(&key) { keys.retain(|x| *x != key); } else { keys.push(key); }
                                set_hidden.set((!keys.is_empty()).then(|| keys.join(",")));
                            }><span class=format!("calendar-swatch calendar-mark--{key}")></span>{label}</button>
                    }).collect_view()}
                </div>
            </div>
            {move || deadlines.error.get().map(|e| view! { <ErrorBox message=e.message/> })}
            {move || match (deadlines.data.get().flatten(), range.get()) {
                (Some(data), Some((grid_start, grid_end))) => {
                    let today = data.today;
                    let hidden = hidden.get().unwrap_or_default();
                    let filter = Filter::from_key(&kind.get().unwrap_or_default());
                    let items: Vec<DeadlineItem> = data.items.into_iter().filter(|i| filter.takes(i.kind) && visible(&hidden, i.kind)).collect();
                    // без подписки: адрес меняется раньше, чем `day` и прочие параметры, и перерисовка по нему читала бы их старые значения
                    let back = here.get_untracked();
                    let stale = move || deadlines.loading.get();
                    match mode.get() {
                        Mode::List => {
                            let selected = day.get();
                            let rows: Vec<_> = items.into_iter().filter(|i| selected.is_none_or(|d| i.date == d)).collect();
                            if rows.is_empty() { return view! { <div class="card cal-list" class:is-stale=stale><EmptyState>"Сроков не найдено"</EmptyState></div> }.into_any(); }
                            let mut grouped: Vec<(NaiveDate, Vec<DeadlineItem>)> = Vec::new();
                            for item in rows { if let Some((_, rows)) = grouped.last_mut().filter(|(d, _)| *d == item.date) { rows.push(item); } else { grouped.push((item.date, vec![item])); } }
                            view! {
                                <div class="dl__list cal-list" class:is-stale=stale>
                                    {selected.map(|d| view! { <p class="cal-list__note">{format!("Показан день: {}. ", day_title(d))}<button class="cal__reset" on:click=move |_| set_day.set(None)>"Показать весь месяц"</button></p> })}
                                    {grouped.into_iter().map(|(date, rows)| {
                                        let back = back.clone();
                                        view! { <section class="day"><div class="day__head"><h2 class="day__title">{day_title(date)}{(date < today).then_some(" · просрочено")}</h2></div>
                                            <div class="card"><ul class="rows">{rows.into_iter().map(|item| view! { <li>{deadline_row(app, item, manager, false, &back)}</li> }).collect_view()}</ul></div>
                                        </section> }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }
                        Mode::Week => {
                            view! {
                                <div class="cweek" class:is-stale=stale>
                                    {grid_start.iter_days().take(7).map(|date| {
                                        let rows: Vec<_> = items.iter().filter(|i| i.date == date).cloned().collect();
                                        let back = back.clone();
                                        let n = rows.len();
                                        view! { <section class="cweek__day" class:is-today=(date == today) class:is-off=(date.weekday().num_days_from_monday() >= 5)>
                                            <header class="cweek__head"><span>{WEEKDAYS[date.weekday().num_days_from_monday() as usize]}</span><b>{date.day()}</b>
                                                {(n > 0).then(|| view! { <span class="cweek__n">{n}</span> })}</header>
                                            <div class="cweek__body">
                                                {if rows.is_empty() { view! { <p class="cweek__empty">"—"</p> }.into_any() }
                                                else { rows.into_iter().map(|item| cal_item(app, item, manager, &back)).collect_view().into_any() }}
                                            </div>
                                        </section> }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }
                        Mode::Month => {
                            let first = current_month.get().unwrap_or_else(|| month_start(today));
                            let last = shift_month(first, 1) - Days::new(1);
                            let selected = day.get().filter(|d| *d >= grid_start && *d <= grid_end).or(Some(today).filter(|d| *d >= grid_start && *d <= grid_end));
                            let weeks = (grid_end - grid_start).num_days() / 7 + 1;
                            let cells = grid_start.iter_days().take_while(|d| *d <= grid_end).map(|date| {
                                let rows: Vec<&DeadlineItem> = items.iter().filter(|i| i.date == date).collect();
                                let marks = KINDS.iter().filter_map(|(kind, key, label)| {
                                    let n = rows.iter().filter(|i| i.kind == *kind).count();
                                    (n > 0).then(|| view! { <span class=format!("calendar-mark calendar-mark--{key}") title=format!("{label}: {n}")>{n}</span> })
                                }).collect_view();
                                let chips = rows.iter().take(3).map(|item| view! {
                                    <span class=format!("cchip ck--{}", kind_key(item.kind)) title=due_hint(item)><b>{due_label(item.kind)}</b>" "{short_address(item)}</span>
                                }).collect_view();
                                let more = rows.len().saturating_sub(3);
                                let late = date < today && !rows.is_empty();
                                view! { <button class="cell calendar-cell" class:cell--today=(date == today) class:cell--off=(date < first || date > last)
                                    class:cell--we=(date.weekday().num_days_from_monday() >= 5)
                                    aria-pressed=(selected == Some(date)).to_string()
                                    aria-label=format!("{}{}{}", format::date_words(date), if rows.is_empty() { String::new() } else { format!(", сроков: {}", rows.len()) }, if late { ", есть просроченные" } else { "" })
                                    on:click=move |_| { set_day.set(Some(date)); }>
                                    <span class="cell__d">{date.day()}</span>
                                    <span class="calendar-chips">{chips}{(more > 0).then(|| view! { <span class="cchip__more">{format!("ещё {more}")}</span> })}</span>
                                    <span class="calendar-marks">{marks}</span>
                                    {late.then(|| view! { <span class="cell__hot" title="Есть просроченные сроки"></span> })}
                                </button> }
                            }).collect_view();
                            let panel_rows: Vec<DeadlineItem> = selected.map(|d| items.iter().filter(|i| i.date == d).cloned().collect()).unwrap_or_default();
                            let panel_title = selected.map(day_title).unwrap_or_else(|| "Выберите день".to_string());
                            let empty = panel_rows.is_empty();
                            view! {
                                <div class="cmonth" class:is-stale=stale style=format!("--weeks:{weeks}")>
                                    <section class="card cmonth__grid" aria-label="Календарь сроков">
                                        <div class="cal__dow cmonth__dow" aria-hidden="true">{WEEKDAYS.iter().map(|d| view! { <span>{*d}</span> }).collect_view()}</div>
                                        <div class="cal__grid cmonth__cells">{cells}</div>
                                    </section>
                                    <aside class="card cmonth__day" aria-label="Сроки выбранного дня">
                                        <header class="cmonth__dayhead"><h2>{panel_title}</h2>
                                            {selected.map(|d| view! { <button class="btn btn--s" on:click=move |_| { set_mode_key.set(Some("list".into())); set_day.set(Some(d)); }>"В списке"</button> })}
                                        </header>
                                        <div class="cmonth__daybody">
                                            {if empty {
                                                view! { <div class="cmonth__free"><b>{if selected.is_some_and(|d| d < today) { "Сроков не было" } else { "Свободный день" }}</b>
                                                    <p>"На выбранную дату сроков нет."</p></div> }.into_any()
                                            } else {
                                                panel_rows.into_iter().map(|item| cal_item(app, item, manager, &back)).collect_view().into_any()
                                            }}
                                        </div>
                                    </aside>
                                </div>
                            }.into_any()
                        }
                    }
                }
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn months_cross_year_and_leap_day() {
        let dec = NaiveDate::from_ymd_opt(2023, 12, 1).unwrap();
        assert_eq!(
            shift_month(dec, 1),
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
        );
        let mar = NaiveDate::from_ymd_opt(2024, 3, 1).unwrap();
        assert_eq!(
            shift_month(mar, -1),
            NaiveDate::from_ymd_opt(2024, 2, 1).unwrap()
        );
        assert_eq!(
            mar - Days::new(1),
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()
        );
    }
    #[test]
    fn kinds_toggle_independently() {
        assert!(!visible("reply,check", DeadlineKind::CitizenReply));
        assert!(!visible("reply,check", DeadlineKind::PrescriptionCheck));
        assert!(visible("reply,check", DeadlineKind::Knm));
        assert_eq!(kind_key(DeadlineKind::OrganizeInspection), "organize");
        assert!(Filter::Knm.takes(DeadlineKind::OrganizeInspection));
        assert!(Filter::Knm.takes(DeadlineKind::Knm));
        assert!(!Filter::Knm.takes(DeadlineKind::CitizenReply));
        assert!(!visible("organize", DeadlineKind::OrganizeInspection));
        assert!(visible("organize", DeadlineKind::Knm));
        assert!(visible("reply,check", DeadlineKind::Unknown));
    }
}
