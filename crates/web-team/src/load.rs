//! «Нагрузка»: кто сколько ведёт и что можно передать. Разметка и классы — из макета `design/load.html`.
use chrono::{Days, NaiveDate};
use dto::{
    InspectorDetail, InspectorId, InspectorLoad, LoadApplyBody, LoadApplyResponse, LoadMove, LoadResponse, LoadSuggestion,
    SuggestedMove,
};
use inspector_web_ui::prelude::*;

/// Числа для плиток: всё считается из ответа `/api/load`.
struct Summary {
    people: i64,
    open: i64,
    average: f64,
    min: i64,
    max: i64,
    /// Сумма «до 5 дней» и у кого она наибольшая.
    soon: i64,
    soon_top: Option<(String, i64)>,
}

fn summarize(list: &[InspectorLoad]) -> Option<Summary> {
    let people = list.len() as i64;
    let open: i64 = list.iter().map(|i| i.open).sum();
    let min = list.iter().map(|i| i.open).min()?;
    let max = list.iter().map(|i| i.open).max()?;
    let soon_top = list.iter().filter(|i| i.reply_soon > 0).max_by_key(|i| (i.reply_soon, -i64::from(i.id))).map(|i| (i.name.clone(), i.reply_soon));
    Some(Summary { people, open, average: open as f64 / people as f64, min, max, soon: list.iter().map(|i| i.reply_soon).sum(), soon_top })
}

/// «у Инспектора 16»: имена в прототипе — «Инспектор N»; любое другое имя остаётся как есть.
fn name_genitive(name: &str) -> String {
    match name.strip_prefix("Инспектор ") {
        Some(rest) => format!("Инспектора {rest}"),
        None => name.to_string(),
    }
}

/// «от пяти перегруженных специалистов», «от одного перегруженного специалиста».
fn from_overloaded(n: usize) -> String {
    const WORDS: [&str; 10] = ["одного", "двух", "трёх", "четырёх", "пяти", "шести", "семи", "восьми", "девяти", "десяти"];
    let who = if n % 10 == 1 && n % 100 != 11 { "перегруженного специалиста" } else { "перегруженных специалистов" };
    match n.checked_sub(1).and_then(|i| WORDS.get(i)) {
        Some(word) => format!("от {word} {who}"),
        None => format!("от {n} {who}"),
    }
}

/// «больше 27 обращений», «больше 21 обращения».
fn more_than(limit: i64) -> String {
    format!("больше {} {}", format::number(limit), format::plural(limit, ["обращения", "обращений", "обращений"]))
}

/// Правый край шкалы: ближайший десяток выше самого загруженного (38 → 40), чтобы полоса не упиралась в край.
fn scale_max(max_open: i64) -> f64 {
    ((max_open / 10 + 1) * 10).max(10) as f64
}

/// Перегружен — у кого открытых больше порога из предложения; пока предложение не пришло, верим отметке сервера.
fn is_over(i: &InspectorLoad, limit: Option<i64>) -> bool {
    limit.map(|l| i.open > l).unwrap_or(i.overloaded)
}

/// Перемещения, сгруппированные «от кого → кому», в порядке предложения.
fn group_moves(moves: Vec<SuggestedMove>) -> Vec<((InspectorId, InspectorId), Vec<SuggestedMove>)> {
    let mut groups: Vec<((InspectorId, InspectorId), Vec<SuggestedMove>)> = Vec::new();
    for m in moves {
        let key = (m.from, m.to);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(m),
            None => groups.push((key, vec![m])),
        }
    }
    groups
}

/// Таблица окна «Что кому передать». Вызывается из отслеживаемого замыкания: имена и подписи берутся из справочника.
fn moves_table(app: App, moves: Vec<SuggestedMove>) -> impl IntoView {
    view! {
        <table class="table moves">
            <thead>
                <tr><th>"Обращение"</th><th>"Суть"</th><th>"Адрес"</th><th class="r">"Срок ответа"</th></tr>
            </thead>
            {group_moves(moves).into_iter().map(|((from, to), list)| view! {
                <tbody>
                    <tr class="moves__group">
                        <th colspan="4">
                            {app.inspector_name(from)}<span class="moves__arrow">"→"</span>{app.inspector_name(to)}
                            <span class="moves__count">{format::count(list.len() as i64, format::APPEALS)}</span>
                        </th>
                    </tr>
                    {list.into_iter().map(|m| {
                        let days = i64::from(m.days_left);
                        view! {
                            <tr>
                                <td><A href=routes::appeal(m.appeal_id) attr:class="linkmore num">"№\u{a0}"{m.appeal_id}</A></td>
                                <td><span class="hstack"><SeverityDot severity=m.severity.get() label=app.severity_label(m.severity)/>{m.problem_label}</span></td>
                                <td class="secondary">{m.address.unwrap_or_else(|| "адрес не указан".to_string())}</td>
                                <td class="r nowrap">{format::days_left_short(days)}</td>
                            </tr>
                        }
                    }).collect_view()}
                </tbody>
            }).collect_view()}
        </table>
    }
}

/// Закреплённые округа в одну ячейку таблицы: два названия и «и ещё N»; полный список — в подсказке.
fn districts_short(list: &[String]) -> String {
    match list {
        [] => "—".to_string(),
        [a, b] => format!("{a}, {b}"),
        [a] => a.clone(),
        [a, b, rest @ ..] => format!("{a}, {b} и ещё {}", rest.len()),
    }
}

/// Заголовок блока в раскрытой строке: «Предписания · 3».
fn section_head(title: &'static str, note: String) -> impl IntoView {
    view! { <div class="load__sec"><b>{title}</b>{(!note.is_empty()).then(|| view! { <span>{note}</span> })}</div> }
}

/// Раскрытая строка специалиста: открытые обращения по приоритету, действующие предписания и плановые КНМ со ссылками.
#[component]
fn InspectorHands(id: InspectorId, today: NaiveDate, districts: Vec<String>) -> impl IntoView {
    let detail = use_query(move || id, |id| async move { api::get::<InspectorDetail>(&format!("/api/management/inspectors/{id}")).await });
    let here = routes::here();
    let week_end = today.checked_add_days(Days::new(7)).unwrap_or(today);
    move || match (detail.data.get(), detail.error.get()) {
        (Some(d), _) => {
            let shown = d.appeals.len() as i64;
            let appeals_note = if d.appeals_total > shown {
                format!("первые {} из {} — по приоритету", format::number(shown), format::number(d.appeals_total))
            } else {
                format!("все {} — по приоритету", format::number(d.appeals_total))
            };
            let districts_line = if districts.is_empty() {
                "Округа не закреплены".to_string()
            } else {
                format!("Закреплён за: {}", districts.join(", "))
            };
            view! {
                <div class="load__who">{districts_line}</div>
                {section_head("Открытые обращения", if d.appeals.is_empty() { String::new() } else { appeals_note })}
                {d.appeals.is_empty().then(|| view! { <EmptyState>"У специалиста нет открытых обращений"</EmptyState> })}
                <ul class="rows">
                    {d.appeals.into_iter().map(|it| view! {
                        <li>
                            <A href=move || routes::with_back(&routes::appeal(it.id), &here.get()) attr:class="row">
                                <div class="row__title"><SeverityDot severity=it.severity.get()/><span>{it.problem}</span></div>
                                <div class="row__meta">{it.address.unwrap_or_else(|| "адрес не указан".to_string())}</div>
                                <div class="row__side"><DueChip days=i64::from(it.days_left)/><Icon name="chevron-right"/></div>
                            </A>
                        </li>
                    }).collect_view()}
                </ul>
                {section_head("Действующие предписания", if d.prescriptions.is_empty() { String::new() } else { format::number(d.prescriptions.len() as i64) })}
                {d.prescriptions.is_empty().then(|| view! { <EmptyState>"Действующих предписаний нет"</EmptyState> })}
                <ul class="rows">
                    {d.prescriptions.into_iter().map(|p| {
                        let overdue = p.status.as_deref().is_some_and(|s| s.starts_with("срок истёк"));
                        let when = [
                            p.deadline.map(|d| format!("срок до {}", format::date_short(d))),
                            p.check_date.map(|d| format!("проверка {}", format::date_short(d))),
                        ].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                        let address = p.address.clone().unwrap_or_else(|| "адрес не указан".to_string());
                        let inner = view! {
                            <div class="row__title"><span>{p.violation.clone().unwrap_or_else(|| "Предписание".to_string())}</span>
                                {p.number.clone().map(|n| view! { <span class="secondary">{format!(" № {n}")}</span> })}
                                {p.demo.then(|| view! { <DemoTag/> })}</div>
                            <div class="row__meta">{format!("{address} · {when}")}</div>
                            <div class="row__side">
                                <span class=if overdue { "chip chip--critical" } else { "chip" }>{p.status.clone().unwrap_or_default()}</span>
                                {p.house_id.is_some().then(|| view! { <Icon name="chevron-right"/> })}
                            </div>
                        };
                        match p.house_id {
                            Some(house) => view! { <li><A href=move || routes::with_back(&routes::house(house), &here.get()) attr:class="row">{inner}</A></li> }.into_any(),
                            None => view! { <li><div class="row">{inner}</div></li> }.into_any(),
                        }
                    }).collect_view()}
                </ul>
                {section_head("Выдано за неделю", if d.issued_week.is_empty() { String::new() } else { format::number(d.issued_week.len() as i64) })}
                {d.issued_week.is_empty().then(|| view! { <EmptyState>"За неделю предписания не выдавались"</EmptyState> })}
                <ul class="rows">
                    {d.issued_week.into_iter().map(|p| {
                        let when = [
                            p.issued.map(|d| format!("выдано {}", format::date_short(d))),
                            p.deadline.map(|d| format!("срок до {}", format::date_short(d))),
                            p.check_date.map(|d| format!("проверка {}", format::date_short(d))),
                        ].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                        let address = p.address.clone().unwrap_or_else(|| "адрес не указан".to_string());
                        let status = p.status.clone().unwrap_or_default();
                        let class = if status == "не исполнено" { "chip chip--critical" } else { "chip" };
                        let inner = view! {
                            <div class="row__title"><span>{p.violation.clone().unwrap_or_else(|| "Предписание".to_string())}</span>
                                {p.number.clone().map(|n| view! { <span class="secondary">{format!(" № {n}")}</span> })}</div>
                            <div class="row__meta">{format!("{address} · {when}")}</div>
                            <div class="row__side"><span class=class>{status}</span><Icon name="chevron-right"/></div>
                        };
                        match (p.appeal_id, p.house_id) {
                            (Some(id), _) => view! { <li><A href=move || routes::with_back(&routes::appeal(id), &here.get()) attr:class="row">{inner}</A></li> }.into_any(),
                            (None, Some(house)) => view! { <li><A href=move || routes::with_back(&routes::house(house), &here.get()) attr:class="row">{inner}</A></li> }.into_any(),
                            (None, None) => view! { <li><div class="row">{inner}</div></li> }.into_any(),
                        }
                    }).collect_view()}
                </ul>
                {section_head("Итоги КНМ за неделю", if d.knm_results_week.is_empty() { String::new() } else { format::number(d.knm_results_week.len() as i64) })}
                {d.knm_results_week.is_empty().then(|| view! { <EmptyState>"За неделю итоги проверок не отмечались"</EmptyState> })}
                <ul class="rows">
                    {d.knm_results_week.into_iter().map(|k| view! {
                        <li>
                            <A href=move || routes::with_back(&routes::appeal(k.appeal_id), &here.get()) attr:class="row">
                                <div class="row__title"><span>{k.problem}</span><span class="secondary">{format!(" · обращение № {}", k.appeal_id)}</span></div>
                                <div class="row__meta">{format!("{} · проведено {}", k.address.unwrap_or_else(|| "адрес не указан".to_string()), format::date_short(k.date))}</div>
                                <div class="row__side">
                                    <span class=if k.violation { "chip chip--warning" } else { "chip" }>{if k.violation { "нарушение выявлено" } else { "нарушений нет" }}</span>
                                    <Icon name="chevron-right"/>
                                </div>
                            </A>
                        </li>
                    }).collect_view()}
                </ul>
                {section_head("Плановые КНМ", if d.knm.is_empty() { String::new() } else { format::number(d.knm.len() as i64) })}
                {d.knm.is_empty().then(|| view! { <EmptyState>"Плановых контрольных мероприятий нет"</EmptyState> })}
                <ul class="rows">
                    {d.knm.into_iter().map(|k| {
                        let soon = k.date <= week_end;
                        view! {
                            <li>
                                <A href=move || routes::with_back(&routes::appeal(k.appeal_id), &here.get()) attr:class="row">
                                    <div class="row__title"><span>{k.problem}</span><span class="secondary">{format!(" · обращение № {}", k.appeal_id)}</span></div>
                                    <div class="row__meta">{k.address.unwrap_or_else(|| "адрес не указан".to_string())}</div>
                                    <div class="row__side">
                                        <span class=if soon { "chip chip--warning" } else { "chip" }>{format::date_with_weekday(k.date)}</span>
                                        <Icon name="chevron-right"/>
                                    </div>
                                </A>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            }.into_any()
        }
        (None, Some(e)) => view! { <div style="padding:12px 20px"><ErrorBox message=e.message/></div> }.into_any(),
        _ => view! { <Loading/> }.into_any(),
    }
}

#[component]
pub fn LoadPage() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Нагрузка")]);
    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Нагрузка"</h1>
                    <p class="page__sub">"Кто сколько ведёт и что можно передать, чтобы сроки не горели"</p>
                </div>
            </div>
            <LoadPanel/>
        </main>
    }
}

/// Выбранный на карте округ: его название и сколько открытых обращений округа у каждого специалиста.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadFocus {
    pub district: String,
    pub open: Vec<(InspectorId, i64)>,
    /// Закреплённые за округом: они идут первыми и подсвечены.
    pub assigned: Vec<InspectorId>,
}

/// Плитки нагрузки, предложение передачи и таблица специалистов. С `focus` сверху закреплённые за выбранным округом,
/// у остальных цифра у имени показывает, сколько обращений округа они всё же ведут, а те, у кого их нет, приглушены.
#[component]
pub fn LoadPanel(#[prop(into, optional)] focus: Signal<Option<LoadFocus>>) -> impl IntoView {
    let app = use_app();
    let load = use_query(|| (), |_| async { api::get::<LoadResponse>("/api/load").await });
    let suggest = use_query(|| (), |_| async { api::get::<LoadSuggestion>("/api/load/suggest").await });
    let limit = Memo::new(move |_| suggest.data.with(|s| s.as_ref().map(|s| s.limit)));
    let list_open = RwSignal::new(false);
    // раскрыта одна строка специалиста
    let opened = RwSignal::new(None::<InspectorId>);
    let apply = Mutation::new();

    // «Передать»: те же перемещения, что в предложении на экране
    let transfer = move || {
        let moves: Vec<LoadMove> = suggest
            .data
            .with_untracked(|s| s.as_ref().map(|s| s.moves.iter().map(|m| LoadMove { appeal_id: m.appeal_id, to: m.to }).collect()))
            .unwrap_or_default();
        if moves.is_empty() {
            return;
        }
        let body = LoadApplyBody { moves, author: None };
        apply.run(async move { api::post::<LoadApplyResponse, _>("/api/load/apply", &body).await }, move |done| {
            apply.toaster.show(format!("Передано {}", format::count(done.moved, format::APPEALS)));
            list_open.try_set(false);
        });
    };
    let transfer_label = move || if apply.busy.get() { "Передаём…" } else { "Передать" };

    view! {
            {move || match (load.data.get(), load.error.get()) {
                (Some(data), _) => match summarize(&data.inspectors) {
                    Some(s) => {
                        let limit = limit.get();
                        let over = data.inspectors.iter().filter(|i| is_over(i, limit)).count() as i64;
                        let over_sub = match limit {
                            Some(l) => format!("{} в работе", more_than(l)),
                            None => "заметно больше среднего по отделу".to_string(),
                        };
                        let soon_sub = match s.soon_top {
                            Some((name, n)) => format!("{} из них — у {}", format::number(n), name_genitive(&name)),
                            None => "близких сроков ответа ни у кого нет".to_string(),
                        };
                        let over_dot = if over > 0 { "dot dot--serious" } else { "dot dot--good" };
                        view! {
                            <section class="grid grid--kpi" aria-label="Нагрузка отдела">
                                <Stat label="В работе у отдела" value=format::number(s.open) sub=format::count(s.people, format::SPECIALISTS)/>
                                <Stat label="В среднем на специалиста" value=format::number(s.average.round() as i64)
                                    sub=format!("от {} до {}", format::number(s.min), format::number(s.max))/>
                                <Stat label="Перегружены" value=format::number(over) sub=over_sub dot=over_dot/>
                                <Stat label="Ответить за 5 дней" value=format::number(s.soon) sub=soon_sub dot="dot dot--warning"/>
                            </section>
                        }.into_any()
                    }
                    None => view! { <div class="card"><EmptyState>"В отделе пока нет специалистов: нагрузку считать не по кому"</EmptyState></div> }.into_any(),
                },
                (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}

            // предложение помощника: решение остаётся за человеком
            {move || match (suggest.data.get(), suggest.error.get()) {
                (Some(s), _) if s.total > 0 && !s.moves.is_empty() => {
                    let after = if s.after.min == s.after.max {
                        format!("по {}", format::number(s.after.max))
                    } else {
                        format!("от {} до {}", format::number(s.after.min), format::number(s.after.max))
                    };
                    view! {
                        <section class="card offer" style="margin-top:16px">
                            <div class="offer__icon"><Icon name="shuffle" class="icon--l"/></div>
                            <div>
                                <div class="offer__title">{format!("Можно передать {} {}", format::count(s.total, format::APPEALS), from_overloaded(s.from.len()))}</div>
                                <div class="offer__text">
                                    {format!("Только работа с документами: обращения с назначенной проверкой остаются у тех, кто их ведёт. После передачи у каждого будет {after}.")}
                                </div>
                            </div>
                            <span class="spacer"></span>
                            <button class="btn" on:click=move |_| list_open.set(true)>"Показать список"</button>
                            <button class="btn btn--primary" disabled=move || apply.busy.get() on:click=move |_| transfer()>{transfer_label}</button>
                        </section>
                    }.into_any()
                }
                (Some(s), _) => {
                    // порог превышен, но забирать нечего: у перегруженных всё уже в работе
                    let stuck = !s.from.is_empty() || load.data.with(|d| d.as_ref().is_some_and(|d| d.inspectors.iter().any(|i| i.open > s.limit)));
                    let (title, text) = if stuck {
                        ("Передавать нечего: у перегруженных специалистов всё уже в работе", "Передаются только обращения, по которым работа не начата.".to_string())
                    } else {
                        ("Нагрузка ровная: передавать нечего", format!("Ни у кого нет {} в работе.", more_than(s.limit)))
                    };
                    view! {
                        <section class="card offer" style="margin-top:16px">
                            <div class="offer__icon"><Icon name="circle-check" class="icon--l"/></div>
                            <div>
                                <div class="offer__title">{title}</div>
                                <div class="offer__text">{text}</div>
                            </div>
                        </section>
                    }.into_any()
                }
                (None, Some(e)) => view! { <div style="margin-top:16px"><ErrorBox message=e.message/></div> }.into_any(),
                _ => ().into_any(),
            }}
            {move || apply.error.get().map(|e| view! { <div style="margin-top:16px"><ErrorBox message=e/></div> })}

            {move || load.data.get().filter(|d| !d.inspectors.is_empty()).map(|data| {
                let limit = limit.get();
                let today = data.today;
                let selected = focus.get();
                let assigned = selected.as_ref().map(|f| f.assigned.clone()).unwrap_or_default();
                let mut list = data.inspectors;
                // закреплённые за выбранным округом — сверху, дальше по числу открытых
                list.sort_by(|a, b| assigned.contains(&b.id).cmp(&assigned.contains(&a.id)).then(b.open.cmp(&a.open)).then(a.id.cmp(&b.id)));
                let average = list.iter().map(|i| i.open).sum::<i64>() as f64 / list.len() as f64;
                let scale = scale_max(list.iter().map(|i| i.open).max().unwrap_or(0));
                view! {
                    <section class="card" style="margin-top:16px" class:is-stale=move || load.loading.get()>
                        <div class="card__head">
                            <h2 class="card__title">"Специалисты"</h2>
                            <span class="card__note">{move || match focus.get() {
                                Some(f) => format!("подсвечены закреплённые за округом «{}» · цифра у имени — открытые обращения этого округа", f.district),
                                None => "черта на полосе — среднее по отделу · строка раскрывается: обращения, предписания, КНМ, итоги недели".to_string(),
                            }}</span>
                        </div>
                        <div class="card__body">
                            <div class="load">
                                <div class="load__head">
                                    <div class="load__h">"Специалист"</div>
                                    <div class="load__h load__h--open r" title="Общее количество обращений в работе у специалиста">"Всего в работе"</div>
                                    <div class="load__h r">"Срочные"</div><div class="load__h r">"До 5 дней"</div>
                                    <div class="load__h">"Закреплённые округа"</div>
                                    <div class="load__h r" title="Действующие предписания">"Предписания"</div>
                                    <div class="load__h r" title="Контрольные мероприятия на ближайшие 7 дней">"КНМ, 7 дн."</div>
                                    <div class="load__h r" title="Предписания, выданные за последние 7 дней">"Выдано, 7 дн."</div>
                                    <div class="load__h r" title="Контрольные мероприятия с отмеченным итогом за последние 7 дней; в скобках — с нарушением">"Итоги КНМ, 7 дн."</div>
                                </div>
                                {list.into_iter().map(|i| {
                                    let id = i.id;
                                    let is_open = move || opened.get() == Some(id);
                                    let in_focus = move || focus.with(|f| f.as_ref().map(|f| f.open.iter().find(|(who, _)| *who == id).map_or(0, |(_, n)| *n)));
                                    let is_assigned = move || focus.with(|f| f.as_ref().is_some_and(|f| f.assigned.contains(&id)));
                                    let zero = |n: i64| if n > 0 { "r secondary" } else { "r muted" };
                                    let zero_text = |n: i64| if n > 0 { format::number(n) } else { "—".to_string() };
                                    let all_districts = i.districts.join(", ");
                                    view! {
                                        // щелчок ловит вся строка; кнопка в первой ячейке — чтобы строка раскрывалась с клавиатуры
                                        <div class="load__row" class:is-dim=move || !is_assigned() && in_focus() == Some(0) class:is-assigned=is_assigned
                                            on:click=move |_| opened.update(|o| *o = if *o == Some(id) { None } else { Some(id) })>
                                            <button class="load__name" aria-expanded=move || is_open().to_string() title="Показать обращения, предписания и КНМ специалиста">
                                                <Icon name="chevron-right" class="icon--s"/>
                                                <b>{i.name.clone()}</b>
                                                {move || (app.inspector.get() == id).then(|| view! { <span class="chip chip--outline you">"вы"</span> })}
                                                {move || in_focus().filter(|n| *n > 0).map(|n| view! {
                                                    <span class="load__focus" title=format!("В выбранном округе: {}", format::count(n, format::APPEALS))>{format::number(n)}</span>
                                                })}
                                            </button>
                                            <MeterBar value=i.open as f64 max=scale tick=average serious=is_over(&i, limit)/>
                                            <div class="r"><b>{format::number(i.open)}</b></div>
                                            <div class="r secondary">{format::number(i.urgent)}</div>
                                            <div class="r secondary">{format::number(i.reply_soon)}</div>
                                            <div class="load__districts" title=all_districts>{districts_short(&i.districts)}</div>
                                            <div class=zero(i.prescriptions)>{zero_text(i.prescriptions)}</div>
                                            <div class=zero(i.knm_7d)>{zero_text(i.knm_7d)}</div>
                                            <div class=zero(i.issued_7d)>{zero_text(i.issued_7d)}</div>
                                            <div class=zero(i.knm_done_7d) title=format!("Проведено {}, из них с нарушением {}", i.knm_done_7d, i.knm_violations_7d)>
                                                {if i.knm_done_7d > 0 { format!("{} ({})", i.knm_done_7d, i.knm_violations_7d) } else { "—".to_string() }}
                                            </div>
                                        </div>
                                        <Show when=is_open>
                                            <div class="load__detail"><InspectorHands id=id today=today districts=i.districts.clone()/></div>
                                        </Show>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    </section>
                }
            })}

            <Modal open=list_open title="Что кому передать" wide=true footer=move || view! {
                <span class="modal__note">"Обращения с назначенной проверкой остаются у тех, кто их ведёт"</span>
                <button class="btn" on:click=move |_| list_open.set(false)>"Закрыть"</button>
                <button class="btn btn--primary" disabled=move || apply.busy.get() on:click=move |_| transfer()>{transfer_label}</button>
            }>
                // окно закрывает страницу: если передать не удалось, ошибка должна быть видна и здесь
                {move || apply.error.get().map(|e| view! { <ErrorBox message=e/> })}
                {move || suggest.data.get().map(|s| moves_table(app, s.moves))}
            </Modal>
    }
}
