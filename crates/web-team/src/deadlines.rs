//! «Сроки»: всё, что истекает у специалиста или у отдела, по дням. Макета нет — язык тот же, что в `design/my-day.html`.
use chrono::{Days, NaiveDate};
use dto::{DeadlineItem, DeadlineKind, DeadlinesQuery, DeadlinesResponse};
use inspector_web_ui::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::query_signal_with_options;

/// Сколько сроков показываем: у отдела их сотни, дальше список никто не читает.
const LIMIT: u32 = 200;
const PERIODS: [i32; 3] = [7, 14, 30];
const DEFAULT_PERIOD: i32 = 14;

/// Чьи сроки на экране.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Mine,
    All,
}

/// Сроки одного дня; `late` — всё, что раньше сегодня, одной группой.
struct Group {
    title: String,
    note: Option<String>,
    late: bool,
    items: Vec<DeadlineItem>,
}

/// «19 ноября, четверг»
fn day_title(d: NaiveDate) -> String {
    format!("{}, {}", format::date_words(d), format::weekday(d))
}

/// Плашка срока: «просрочено 2 дня», «сегодня», «завтра», «через 3 дня».
fn due_phrase(days: i64) -> String {
    if days > 1 { format!("через {}", format::count(days, format::DAYS)) } else { format::days_left_short(days) }
}

/// Значок и подпись вида срока.
fn kind_view(kind: DeadlineKind) -> (&'static str, &'static str) {
    match kind {
        DeadlineKind::CitizenReply => ("message-square-text", "ответ заявителю"),
        DeadlineKind::UkAnswer => ("mail", "ответ УК"),
        DeadlineKind::OrganizeInspection => ("calendar", "организовать проверку"),
        DeadlineKind::Knm => ("map-pinned", "проверка"),
        DeadlineKind::PrescriptionDeadline => ("file-text", "срок предписания"),
        DeadlineKind::PrescriptionCheck => ("map-pinned", "проверка предписания"),
    }
}

/// Сервер отдаёт сроки от ранних к поздним: всё, что раньше `today`, уходит в «Просрочено», дальше — по дням.
fn group_by_day(items: Vec<DeadlineItem>, today: NaiveDate) -> Vec<Group> {
    let tomorrow = today.checked_add_days(Days::new(1));
    let mut groups: Vec<Group> = Vec::new();
    let mut current: Option<Option<NaiveDate>> = None;
    for it in items {
        let day = (it.date >= today).then_some(it.date);
        if current != Some(day) {
            current = Some(day);
            let (title, note) = match day {
                None => ("Просрочено".to_string(), None),
                Some(d) if d == today => ("Сегодня".to_string(), Some(day_title(d))),
                Some(d) if Some(d) == tomorrow => ("Завтра".to_string(), Some(day_title(d))),
                Some(d) => (day_title(d), None),
            };
            groups.push(Group { title, note, late: day.is_none(), items: Vec::new() });
        }
        if let Some(g) = groups.last_mut() {
            g.items.push(it);
        }
    }
    groups
}

/// Строка срока: ведёт в обращение, а срок по предписанию — в дом. Вызывается из отслеживаемого замыкания:
/// имя специалиста берётся из справочника.
fn deadline_row(app: App, item: DeadlineItem, with_owner: bool) -> impl IntoView {
    let (icon, kind) = kind_view(item.kind);
    let days = i64::from(item.days);
    let href = item.appeal_id.map(routes::appeal).or(item.house_id.map(routes::house));
    let owner = if with_owner { item.assignee.map(|id| app.inspector_name(id)) } else { None };
    let reference = match (item.appeal_id, item.prescription_id.clone()) {
        (Some(id), _) => Some(view! { "обращение №\u{a0}"{id} }.into_any()),
        (None, Some(number)) => Some(view! { "предписание "{number}<DemoTag/> }.into_any()),
        _ => None,
    };
    let linked = href.is_some();
    let body = view! {
        <span class="kind due__kind"><Icon name=icon/>{kind}</span>
        <span class="due__title">{item.address.clone().unwrap_or_else(|| "адрес не указан".to_string())}</span>
        <span class="due__meta">
            {item.title.clone()}
            {(item.title.is_some() && reference.is_some()).then_some(" · ")}
            {reference}
            {owner.map(|name| view! { " · "{name} })}
        </span>
        <span class="due__side">
            <span class=due_chip_class(days)>{due_phrase(days)}</span>
            {linked.then(|| view! { <Icon name="chevron-right"/> })}
        </span>
    };
    match href {
        Some(href) => view! { <A href=href attr:class="due">{body}</A> }.into_any(),
        None => view! { <div class="due">{body}</div> }.into_any(),
    }
}

/// Переключатель из нескольких положений: нажатое помечено `aria-pressed`.
#[component]
fn Switch<T>(label: &'static str, options: Vec<(T, String)>, #[prop(into)] value: Signal<T>, on_pick: Callback<T>) -> impl IntoView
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
    let stay = || NavigateOptions { replace: true, scroll: false, ..Default::default() };
    let (scope_param, set_scope_param) = query_signal_with_options::<String>("scope", stay());
    let (days_param, set_days_param) = query_signal_with_options::<i32>("days", stay());
    let scope = Memo::new(move |_| if scope_param.get().as_deref() == Some("all") { Scope::All } else { Scope::Mine });
    let period = Memo::new(move |_| days_param.get().filter(|d| PERIODS.contains(d)).unwrap_or(DEFAULT_PERIOD));

    let deadlines = use_query(
        move || (period.get(), (scope.get() == Scope::Mine).then(|| app.inspector.get())),
        |(days, assignee)| async move {
            let query = DeadlinesQuery { days: Some(days), assignee, limit: Some(LIMIT) };
            api::get_with::<DeadlinesResponse, _>("/api/deadlines", &query).await
        },
    );

    let summary = move || {
        deadlines.data.with(|d| {
            d.as_ref().filter(|d| d.total > 0).map(|d| {
                let late = if d.overdue > 0 { format!("из них {} просрочено", format::number(d.overdue)) } else { "просроченных нет".to_string() };
                format!("{} до {}, {late}", format::count(d.total, format::DEADLINES), format::date_words(d.until))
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
                    on_pick=Callback::new(move |d| set_days_param.set((d != DEFAULT_PERIOD).then_some(d)))/>
            </div>

            // обновить не удалось: прежний список остаётся на месте, ошибка — над ним
            {move || deadlines.error.get().filter(|_| deadlines.data.with(Option::is_some)).map(|e| view! {
                <div style="margin-bottom:16px"><ErrorBox message=e.message/></div>
            })}
            {move || match (deadlines.data.get(), deadlines.error.get()) {
                (Some(data), _) if data.items.is_empty() => view! {
                    <div class="card" class:is-stale=move || deadlines.loading.get()>
                        <EmptyState>{format!("Сроков в ближайшие {} нет", format::count(i64::from(period.get_untracked()), format::DAYS))}</EmptyState>
                    </div>
                }.into_any(),
                (Some(data), _) => {
                    let today = app.today().unwrap_or(data.today);
                    let with_owner = scope.get_untracked() == Scope::All;
                    let shown = data.items.len() as i64;
                    let cut = shown < data.total;
                    let groups = group_by_day(data.items, today);
                    let last = groups.len().saturating_sub(1);
                    view! {
                        <div class:is-stale=move || deadlines.loading.get()>
                            {groups.into_iter().enumerate().map(|(i, g)| {
                                let count = format::count(g.items.len() as i64, format::DEADLINES);
                                // список обрезан по числу строк: последний день показан не целиком
                                let count = if cut && i == last { format!("{count}, день показан не целиком") } else { count };
                                view! {
                                    <section class="day">
                                        <div class="day__head">
                                            <h2 class="day__title" class:day__title--late=g.late>
                                                {g.late.then(|| view! { <span class="dot dot--critical"></span> })}
                                                {g.title}
                                            </h2>
                                            {g.note.map(|n| view! { <span class="card__note">{n}</span> })}
                                            <span class="spacer"></span>
                                            <span class="card__note num">{count}</span>
                                        </div>
                                        <div class="card">
                                            <ul class="rows">
                                                {g.items.into_iter().map(|it| view! { <li>{deadline_row(app, it, with_owner)}</li> }).collect_view()}
                                            </ul>
                                        </div>
                                    </section>
                                }
                            }).collect_view()}
                            {cut.then(|| view! {
                                <p class="due-more">
                                    {format!("Показаны первые {} из {} — ближайшие по дате", format::number(shown), format::number(data.total))}
                                </p>
                            })}
                        </div>
                    }.into_any()
                }
                (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}
