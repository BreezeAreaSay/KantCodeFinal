//! «Сроки»: всё, что истекает у специалиста или у отдела. Слева календарь — по нему выбирают день, под ним фильтр
//! по виду срока; справа короткий список по дням, одинаковые сроки дня свёрнуты в одну строку.
use chrono::{Datelike, Days, NaiveDate};
use dto::{DeadlineItem, DeadlineKind, DeadlinesQuery, DeadlinesResponse};
use inspector_web_ui::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{query_signal_with_options, use_query_map};

/// Сколько сроков берём: календарю нужны все сроки периода, у отдела за 30 дней их около шестисот.
const LIMIT: u32 = 3000;
const PERIODS: [i32; 3] = [7, 14, 30];
const DEFAULT_PERIOD: i32 = 14;
const MONTHS_SHORT: [&str; 12] = [
    "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
];

/// Чьи сроки на экране.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Mine,
    All,
}

/// Какой день выбран в календаре: «просрочено» или конкретная дата.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Late,
    Day(NaiveDate),
}

impl std::str::FromStr for Pick {
    type Err = chrono::ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == "late" { Ok(Self::Late) } else { value.parse().map(Self::Day) }
    }
}

impl std::fmt::Display for Pick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Late => f.write_str("late"),
            Self::Day(day) => day.fmt(f),
        }
    }
}

/// Фильтр по виду срока.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    All,
    Reply,
    Uk,
    Knm,
    Prescription,
}

const FILTERS: [(Filter, &str, &str, &str); 5] = [
    (Filter::All, "", "Все сроки", "calendar-clock"),
    (Filter::Reply, "reply", "Ответы заявителям", "message-square-text"),
    (Filter::Uk, "uk", "Ответы УК", "mail"),
    (Filter::Knm, "inspection", "Проверки по обращениям", "flag"),
    (Filter::Prescription, "prescription", "Предписания", "map-pinned"),
];

impl Filter {
    fn takes(self, kind: DeadlineKind) -> bool {
        match self {
            Filter::All => true,
            Filter::Reply => kind == DeadlineKind::CitizenReply,
            Filter::Uk => kind == DeadlineKind::UkAnswer,
            // проверки по обращениям: срок организовать проверку и назначенное мероприятие
            Filter::Knm => matches!(kind, DeadlineKind::OrganizeInspection | DeadlineKind::Knm),
            Filter::Prescription => matches!(
                kind,
                DeadlineKind::PrescriptionDeadline | DeadlineKind::PrescriptionCheck
            ),
        }
    }
}

fn pick_of(item: &DeadlineItem, today: NaiveDate) -> Pick {
    if item.date < today {
        Pick::Late
    } else {
        Pick::Day(item.date)
    }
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
fn deadline_row(app: App, item: DeadlineItem, with_owner: bool, short: bool, back: &str) -> impl IntoView + use<> {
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
    let reference = match (item.appeal_id, item.prescription_id.clone()) {
        (Some(id), _) => Some(view! { " · обращение №\u{a0}"{id} }.into_any()),
        (None, Some(number)) => Some(view! { " · предписание "{number}<DemoTag/> }.into_any()),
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

/// Календарь: недели строками с понедельника. В клетке — число сроков дня, чем их больше, тем клетка ярче.
/// Нажатие выбирает день, повторное — снимает выбор.
fn calendar(
    items: &[DeadlineItem],
    today: NaiveDate,
    until: NaiveDate,
    filter: Filter,
    pick: Memo<Option<Pick>>,
    set_pick: SignalSetter<Option<Pick>>,
) -> impl IntoView + use<> {
    let mut counts: std::collections::HashMap<NaiveDate, i64> = std::collections::HashMap::new();
    let mut late = 0i64;
    for it in items.iter().filter(|i| filter.takes(i.kind)) {
        match pick_of(it, today) {
            Pick::Late => late += 1,
            Pick::Day(d) => *counts.entry(d).or_default() += 1,
        }
    }
    let max = counts.values().copied().max().unwrap_or(1).max(1);
    let first = today - Days::new(u64::from(today.weekday().num_days_from_monday()));
    let last = until + Days::new(u64::from(6 - until.weekday().num_days_from_monday()));
    let tomorrow = today + Days::new(1);
    let cells = first
        .iter_days()
        .take_while(|d| *d <= last)
        .map(|d| {
            let weekend = d.weekday().num_days_from_monday() >= 5;
            let label = if d == first || d.day() == 1 { format!("{} {}", d.day(), MONTHS_SHORT[d.month0() as usize]) } else { d.day().to_string() };
            if d < today || d > until {
                return view! { <span class="cell cell--off" class:cell--we=weekend><span class="cell__d">{label}</span></span> }.into_any();
            }
            let n = counts.get(&d).copied().unwrap_or(0);
            let level = if n == 0 { 0 } else { ((n * 4 + max - 1) / max).min(4) };
            let hot = n > 0 && d <= tomorrow;
            let title = format!("{}: {}", format::date_words(d), format::count(n, format::DEADLINES));
            view! {
                <button
                    class="cell"
                    class:cell--zero=n == 0
                    class:cell--we=weekend
                    class:cell--today=d == today
                    data-l=level
                    title=title
                    aria-pressed=move || (pick.get() == Some(Pick::Day(d))).to_string()
                    on:click=move |_| set_pick.set((pick.get_untracked() != Some(Pick::Day(d))).then_some(Pick::Day(d)))
                >
                    <span class="cell__d">{label}</span>
                    {hot.then(|| view! { <span class="cell__hot" title="Срок сегодня или завтра"></span> })}
                    <span class="cell__n">{if n > 0 { format::number(n) } else { "·".to_string() }}</span>
                </button>
            }
            .into_any()
        })
        .collect_view();
    view! {
        <section class="card cal" aria-label="Календарь сроков">
            <div class="cal__head"><b>"Календарь"</b><span class="card__note">"нажмите на день"</span></div>
            {if late > 0 {
                view! {
                    <button class="cal__late is-hot"
                        aria-pressed=move || (pick.get() == Some(Pick::Late)).to_string()
                        on:click=move |_| set_pick.set((pick.get_untracked() != Some(Pick::Late)).then_some(Pick::Late))>
                        <Icon name="circle-alert" class="icon--s"/>"Просрочено"<b>{format::number(late)}</b>
                    </button>
                }.into_any()
            } else {
                view! { <div class="cal__late"><Icon name="circle-check" class="icon--s"/>"Просроченных нет"</div> }.into_any()
            }}
            <div class="cal__dow" aria-hidden="true">
                <span>"пн"</span><span>"вт"</span><span>"ср"</span><span>"чт"</span><span>"пт"</span><span>"сб"</span><span>"вс"</span>
            </div>
            <div class="cal__grid">{cells}</div>
            <div class="cal__foot">
                "меньше"<i></i><i></i><i></i><i></i><i></i>"больше"
                <Show when=move || pick.get().is_some()>
                    <button class="cal__reset" on:click=move |_| set_pick.set(None)>"все дни"</button>
                </Show>
            </div>
        </section>
    }
}

/// Сроки одного дня. Одинаковых по виду от трёх — одна строка, которая разворачивается.
fn day_block(
    app: App,
    key: Pick,
    items: Vec<DeadlineItem>,
    today: NaiveDate,
    with_owner: bool,
    open: RwSignal<Vec<String>>,
    back: &str,
) -> impl IntoView + use<> {
    let tomorrow = today + Days::new(1);
    let (title, note, late) = match key {
        Pick::Late => ("Просрочено".to_string(), None, true),
        Pick::Day(d) if d == today => ("Сегодня".to_string(), Some(day_title(d)), false),
        Pick::Day(d) if d == tomorrow => ("Завтра".to_string(), Some(day_title(d)), false),
        Pick::Day(d) => (day_title(d), None, false),
    };
    let count = format::count(items.len() as i64, format::DEADLINES);
    // виды в порядке первого появления
    let mut by_kind: Vec<(DeadlineKind, Vec<DeadlineItem>)> = Vec::new();
    for it in items {
        match by_kind.iter_mut().find(|(k, _)| *k == it.kind) {
            Some((_, xs)) => xs.push(it),
            None => by_kind.push((it.kind, vec![it])),
        }
    }
    let rows = by_kind
        .into_iter()
        .map(|(kind, xs)| {
            if xs.len() < 3 {
                return xs.into_iter().map(|it| view! { <li>{deadline_row(app, it, with_owner, false, back)}</li> }).collect_view().into_any();
            }
            let (icon, _, forms) = kind_view(kind);
            let id = format!("{key:?}|{}", kind_view(kind).1);
            let named: Vec<String> = xs.iter().filter_map(|i| i.address.as_deref().filter(|a| !a.is_empty()).map(street_short)).collect();
            let names = if named.is_empty() { "без адреса".to_string() } else { named.iter().take(3).cloned().collect::<Vec<_>>().join(", ") };
            let rest = xs.len() - named.len().min(3);
            let worst_item = xs.iter().min_by_key(|i| i.days).expect("непустая группа");
            let worst = i64::from(worst_item.days);
            let hint = due_hint(worst_item);
            let head = format::count(xs.len() as i64, forms);
            let id_open = id.clone();
            let is_open = Memo::new(move |_| open.with(|o| o.contains(&id_open)));
            let separator = if back.contains('?') { '&' } else { '?' };
            let group = api::query_string(&std::collections::BTreeMap::from([("group", &id)]));
            let group = group.trim_start_matches('?');
            let back = if back.split(['?', '&']).any(|part| part == group) {
                back.to_owned()
            } else {
                format!("{back}{separator}{group}")
            };
            view! {
                <li class="group" class:is-open=is_open>
                    <button class="drow group__toggle" aria-expanded=move || is_open.get().to_string()
                        on:click=move |_| open.update(|o| if let Some(i) = o.iter().position(|x| *x == id) { o.remove(i); } else { o.push(id.clone()); })>
                        <span class="kind"><Icon name=icon/><b>{head}</b></span>
                        <span class="drow__main">
                            <span>{names}</span>
                            {(rest > 0).then(|| view! { <span class="group__more">{format!(" и ещё {}", format::number(rest as i64))}</span> })}
                        </span>
                        <span></span>
                        <span class=due_chip_class(worst) title=hint>{format::due_phrase(due_label(kind), worst)}</span>
                        <Icon name="chevron-right" class="icon--s drow__chev"/>
                    </button>
                    <Show when=move || is_open.get()>
                        <ul class="group__items">
                            {xs.clone().into_iter().map(|it| view! { <li>{deadline_row(app, it, with_owner, true, &back)}</li> }).collect_view()}
                        </ul>
                    </Show>
                </li>
            }
            .into_any()
        })
        .collect_view();
    view! {
        <section class="day">
            <div class="day__head">
                <h2 class="day__title" class:day__title--late=late>
                    {late.then(|| view! { <span class="dot dot--critical"></span> })}
                    {title}
                </h2>
                {note.map(|n| view! { <span class="card__note">{n}</span> })}
                <span class="spacer"></span>
                <span class="card__note num">{count}</span>
            </div>
            <div class="card"><ul class="rows">{rows}</ul></div>
        </section>
    }
}

/// Переключатель из нескольких положений: нажатое помечено `aria-pressed`.
#[component]
fn Switch<T>(
    label: &'static str,
    options: Vec<(T, String)>,
    #[prop(into)] value: Signal<T>,
    on_pick: Callback<T>,
) -> impl IntoView
where
    T: Copy + PartialEq + Send + Sync + 'static,
{
    view! {
        <div class="segmented" role="group" aria-label=label>
            {options.into_iter().map(|(option, text)| view! {
                <button aria-pressed=move || (value.get() == option).to_string() on:click=move |_| on_pick.run(option)>{text}</button>
            }).collect_view()}
        </div>
    }
}

#[component]
pub fn DeadlinesPage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Сроки")]);

    // область и период живут в адресе: после возврата из обращения список тот же
    let stay = || NavigateOptions {
        replace: true,
        scroll: false,
        ..Default::default()
    };
    let (scope_param, set_scope_param) = query_signal_with_options::<String>("scope", stay());
    let (days_param, set_days_param) = query_signal_with_options::<i32>("days", stay());
    let (pick, set_pick) = query_signal_with_options::<Pick>("day", stay());
    let (kind, set_kind) = query_signal_with_options::<String>("kind", stay());
    let here = routes::here();
    let filter = Memo::new(move |_| {
        kind.with(|kind| FILTERS.iter().find(|f| Some(f.1) == kind.as_deref()).map_or(Filter::All, |f| f.0))
    });
    let scope = Memo::new(move |_| {
        if app.inspector.get() == 0 || scope_param.get().as_deref() == Some("all") {
            Scope::All
        } else {
            Scope::Mine
        }
    });
    let period = Memo::new(move |_| {
        days_param
            .get()
            .filter(|d| PERIODS.contains(d))
            .unwrap_or(DEFAULT_PERIOD)
    });

    let deadlines = use_query(
        move || {
            (
                period.get(),
                (scope.get() == Scope::Mine).then(|| app.inspector.get()),
            )
        },
        |(days, assignee)| async move {
            let query = DeadlinesQuery {
                days: Some(days),
                assignee,
                limit: Some(LIMIT),
            };
            api::get_with::<DeadlinesResponse, _>("/api/deadlines", &query).await
        },
    );

    let query = use_query_map();
    let open = RwSignal::new(query.with_untracked(|q| q.get("group").into_iter().collect::<Vec<_>>()));
    Effect::new(move |previous: Option<(Scope, i32)>| {
        let current = (scope.get(), period.get());
        if previous.is_some_and(|previous| previous != current) {
            open.set(Vec::new());
        }
        current
    });

    let summary = move || {
        deadlines.data.with(|d| {
            d.as_ref().filter(|d| d.total > 0).map(|d| {
                let late = if d.overdue > 0 {
                    format!("из них {} просрочено", format::number(d.overdue))
                } else {
                    "просроченных нет".to_string()
                };
                format!(
                    "{} до {}, {late}",
                    format::count(d.total, format::DEADLINES),
                    format::date_words(d.until)
                )
            })
        })
    };

    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Сроки"</h1>
                    <p class="page__sub">{move || summary().unwrap_or_else(|| "Ответы, проверки и предписания по дням".to_string())}</p>
                </div>
                <span class="spacer"></span>
                <Switch label="Чьи сроки" value=scope
                    options=vec![(Scope::Mine, "Мои".to_string()), (Scope::All, "Все".to_string())]
                    on_pick=Callback::new(move |s| set_scope_param.set((s == Scope::All).then(|| "all".to_string())))/>
                <Switch label="На сколько дней вперёд" value=period
                    options=PERIODS.iter().map(|d| (*d, format::count(i64::from(*d), format::DAYS))).collect()
                    on_pick=Callback::new(move |d| {
                        set_days_param.set((d != DEFAULT_PERIOD).then_some(d));
                        if let Some(Pick::Day(day)) = pick.get_untracked()
                            && let Some(today) = app.today()
                            && (day - today).num_days() > i64::from(d)
                        {
                            set_pick.set(None);
                        }
                    })/>
            </div>

            // обновить не удалось: прежний список остаётся на месте, ошибка — над ним
            {move || deadlines.error.get().filter(|_| deadlines.data.with(Option::is_some)).map(|e| view! {
                <div style="margin-bottom:16px"><ErrorBox message=e.message/></div>
            })}
            {move || match (deadlines.data.get(), deadlines.error.get()) {
                (Some(data), _) => {
                    let today = app.today().unwrap_or(data.today);
                    let with_owner = scope.get_untracked() == Scope::All;
                    let shown = data.items.len() as i64;
                    let cut = shown < data.total;
                    let until = data.until;
                    let items = data.items;
                    let items_cal = items.clone();
                    let items_kinds = items.clone();
                    view! {
                        <div class="dl" class:is-stale=move || deadlines.loading.get()>
                            <aside class="dl__side">
                                {move || calendar(&items_cal, today, until, filter.get(), pick, set_pick)}
                                {
                                    let items = items_kinds;
                                    move || {
                                        let p = pick.get();
                                        let in_day: Vec<&DeadlineItem> = items.iter().filter(|i| p.is_none_or(|p| pick_of(i, today) == p)).collect();
                                        view! {
                                            <section class="card kinds" aria-label="Вид срока">
                                                {FILTERS.iter().map(|&(f, key, label, icon)| {
                                                    let n = in_day.iter().filter(|i| f.takes(i.kind)).count() as i64;
                                                    view! {
                                                        <button aria-pressed=move || (filter.get() == f).to_string() disabled=n == 0 && f != Filter::All
                                                            on:click=move |_| set_kind.set((!key.is_empty()).then(|| key.to_string()))>
                                                            <Icon name=icon/>{label}<b>{format::number(n)}</b>
                                                        </button>
                                                    }
                                                }).collect_view()}
                                            </section>
                                        }
                                    }
                                }
                            </aside>
                            <section class="dl__list">
                                {move || {
                                    let (p, f) = (pick.get(), filter.get());
                                    let mut days: Vec<(Pick, Vec<DeadlineItem>)> = Vec::new();
                                    for it in items.iter().filter(|i| f.takes(i.kind) && p.is_none_or(|p| pick_of(i, today) == p)) {
                                        let key = pick_of(it, today);
                                        match days.iter_mut().find(|(k, _)| *k == key) {
                                            Some((_, xs)) => xs.push(it.clone()),
                                            None => days.push((key, vec![it.clone()])),
                                        }
                                    }
                                    if days.is_empty() {
                                        let message = match p {
                                            Some(Pick::Day(day)) => format!("На {} сроков этого вида нет", format::date_words(day)),
                                            Some(Pick::Late) => "Просроченных сроков этого вида нет".into(),
                                            None => "На выбранный период сроков этого вида нет".into(),
                                        };
                                        return view! { <div class="card"><EmptyState>{message}</EmptyState></div> }.into_any();
                                    }
                                    let back = here.get();
                                    days.into_iter().map(|(k, xs)| day_block(app, k, xs, today, with_owner, open, &back)).collect_view().into_any()
                                }}
                                {cut.then(|| view! {
                                    <p class="due-more">
                                        {format!("Показаны первые {} из {} — ближайшие по дате", format::number(shown), format::number(data.total))}
                                    </p>
                                })}
                            </section>
                        </div>
                    }.into_any()
                }
                (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}
