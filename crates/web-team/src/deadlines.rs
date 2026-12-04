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
    let (day, set_day) = query_signal_with_options::<NaiveDate>("day", stay());
    let (hidden, set_hidden) = query_signal_with_options::<String>("hidden", stay());
    let (kind, set_kind) = query_signal_with_options::<String>("kind", stay());
    let (inspector, set_inspector) = query_signal_with_options::<i32>("inspector", stay());
    let here = routes::here();
    let manager = app.role() == Some(dto::Role::Manager);
    let current_month = Memo::new(move |_| {
        month
            .get()
            .or_else(|| day.get())
            .or_else(|| app.today())
            .map(month_start)
    });
    let deadlines = use_query(
        move || {
            (
                current_month.get(),
                if manager {
                    inspector.get().filter(|id| *id > 0)
                } else {
                    Some(app.inspector.get())
                },
            )
        },
        |(month, assignee)| async move {
            let Some(from) = month else { return Ok(None) };
            let until = shift_month(from, 1) - Days::new(1);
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
    view! {
        <main class="page">
            <div class="page__head">
                <div><h1 class="page__title">"Календарь"</h1><p class="page__sub">"Ответы, контрольные мероприятия и предписания"</p></div>
                <span class="spacer"></span>
                {manager.then(|| view! {
                    <label>"Инспектор "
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
            </div>
            <div class="kinds calendar-filters" role="group" aria-label="Фильтр сроков">
                {FILTERS.iter().map(|&(filter, key, label)| view! {
                    <button aria-pressed=move || (Filter::from_key(&kind.get().unwrap_or_default()) == filter).to_string()
                        on:click=move |_| set_kind.set((!key.is_empty()).then(|| key.to_string()))>{label}</button>
                }).collect_view()}
            </div>
            {move || deadlines.error.get().map(|e| view! { <ErrorBox message=e.message/> })}
            {move || match deadlines.data.get().flatten() {
                Some(data) => {
                    let today = data.today;
                    let first = current_month.get().unwrap_or_else(|| month_start(today));
                    let last = shift_month(first, 1) - Days::new(1);
                    let grid_start = first - Days::new(u64::from(first.weekday().num_days_from_monday()));
                    let grid_end = last + Days::new(u64::from(6 - last.weekday().num_days_from_monday()));
                    let items = data.items;
                    let grid_items = items.clone();
                    let list_items = items.clone();
                    view! {
                        <div class="dl" class:is-stale=move || deadlines.loading.get()>
                            <aside class="dl__side"><section class="card cal" aria-label="Календарь сроков">
                                <div class="calendar-nav">
                                    <button aria-label="Предыдущий месяц" on:click=move |_| { set_month.set(Some(shift_month(first, -1))); set_day.set(None); }>"←"</button>
                                    <b>{format!("{} {}", ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"][first.month0() as usize], first.year())}</b>
                                    <button aria-label="Следующий месяц" on:click=move |_| { set_month.set(Some(shift_month(first, 1))); set_day.set(None); }>"→"</button>
                                    <button on:click=move |_| { set_month.set(Some(month_start(today))); set_day.set(Some(today)); }>"Сегодня"</button>
                                </div>
                                <div class="cal__dow" aria-hidden="true"><span>"пн"</span><span>"вт"</span><span>"ср"</span><span>"чт"</span><span>"пт"</span><span>"сб"</span><span>"вс"</span></div>
                                <div class="cal__grid">{move || {
                                    let hidden = hidden.get().unwrap_or_default();
                                    let filter = Filter::from_key(&kind.get().unwrap_or_default());
                                    grid_start.iter_days().take_while(|d| *d <= grid_end).map(|date| {
                                        if date < first || date > last { return view! { <span class="cell cell--off"><span class="cell__d">{date.day()}</span></span> }.into_any(); }
                                        let marks = KINDS.iter().filter_map(|(kind,key,label)| {
                                            let n = grid_items.iter().filter(|i| i.date == date && i.kind == *kind && filter.takes(*kind) && visible(&hidden, *kind)).count();
                                            (n > 0).then(|| view! { <span class=format!("calendar-mark calendar-mark--{key}") title=format!("{label}: {n}")>{n}</span> })
                                        }).collect_view();
                                        let late = date < today && grid_items.iter().any(|i| i.date == date && filter.takes(i.kind) && visible(&hidden, i.kind));
                                        view! { <button class="cell calendar-cell" class:cell--today=date == today aria-pressed=move || (day.get() == Some(date)).to_string()
                                            aria-label=format!("{}{}", format::date_words(date), if late { ", есть просроченные сроки" } else { "" })
                                            on:click=move |_| set_day.set((day.get_untracked() != Some(date)).then_some(date))>
                                            <span class="cell__d">{date.day()}{late.then_some(" !")}</span><span class="calendar-marks">{marks}</span>
                                        </button> }.into_any()
                                    }).collect_view()
                                }}</div>
                                <p class="calendar-late">"! — просрочено"</p>
                                <div class="kinds calendar-legend" aria-label="Виды сроков">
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
                            </section></aside>
                            <section class="dl__list">
                                {move || {
                                    let selected = day.get();
                                    let hidden = hidden.get().unwrap_or_default();
                                    let filter = Filter::from_key(&kind.get().unwrap_or_default());
                                    let filtered: Vec<_> = list_items.iter().filter(|i| selected.is_none_or(|d| i.date == d) && filter.takes(i.kind) && visible(&hidden, i.kind)).cloned().collect();
                                    if filtered.is_empty() { return view! { <div class="card"><EmptyState>"Сроков не найдено"</EmptyState></div> }.into_any(); }
                                    let mut grouped: Vec<(NaiveDate, Vec<DeadlineItem>)> = Vec::new();
                                    for item in filtered { if let Some((_, rows)) = grouped.last_mut().filter(|(d, _)| *d == item.date) { rows.push(item); } else { grouped.push((item.date, vec![item])); } }
                                    let back = here.get();
                                    grouped.into_iter().map(|(date, rows)| {
                                        let back = back.clone();
                                        view! { <section class="day"><div class="day__head"><h2 class="day__title">{day_title(date)}{(date < today).then_some(" · просрочено")}</h2></div>
                                            <div class="card"><ul class="rows">{rows.into_iter().map(|item| view! { <li>{deadline_row(app, item, manager, false, &back)}</li> }).collect_view()}</ul></div>
                                        </section> }
                                    }).collect_view().into_any()
                                }}
                            </section>
                        </div>
                    }.into_any()
                }
                None => view! { <Loading/> }.into_any(),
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
