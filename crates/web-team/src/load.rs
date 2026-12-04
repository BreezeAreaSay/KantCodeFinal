//! «Нагрузка»: кто сколько ведёт и что можно передать. Разметка и классы — из макета `design/load.html`.
use dto::{
    InspectorId, InspectorLoad, LoadApplyBody, LoadApplyResponse, LoadMove, LoadResponse, LoadSuggestion, QueueFilters, QueueResponse,
    SuggestedMove,
};
use inspector_web_ui::prelude::*;

/// Сколько обращений специалиста показываем в раскрытой строке.
const FIRST: u32 = 10;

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

/// Первые обращения специалиста по приоритету: раскрытая строка таблицы.
#[component]
fn InspectorAppeals(id: InspectorId) -> impl IntoView {
    let queue = use_query(
        move || id,
        |id| async move {
            let filters = QueueFilters { assignee: Some(id), limit: Some(FIRST), ..Default::default() };
            api::get_with::<QueueResponse, _>("/api/queue", &filters).await
        },
    );
    move || match (queue.data.get(), queue.error.get()) {
        (Some(q), _) if q.items.is_empty() => view! { <EmptyState>"У специалиста нет открытых обращений"</EmptyState> }.into_any(),
        (Some(q), _) => {
            let shown = q.items.len() as i64;
            let note = if q.total > shown {
                format!("Первые {} из {} — по приоритету", format::number(shown), format::number(q.total))
            } else {
                format!("Все {} — по приоритету", format::count(q.total, format::APPEALS))
            };
            view! {
                <ul class="rows">
                    {q.items.into_iter().map(|it| view! {
                        <li>
                            <A href=routes::appeal(it.id) attr:class="row">
                                <div class="row__title"><SeverityDot severity=it.severity.get() label=it.severity_label/><span>{it.problem.label}</span></div>
                                <div class="row__meta">{it.address.unwrap_or_else(|| "адрес не указан".to_string())}</div>
                                <div class="row__side"><DueChip days=i64::from(it.days_left)/><Icon name="chevron-right"/></div>
                            </A>
                        </li>
                    }).collect_view()}
                </ul>
                <div class="load__more">{note}</div>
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
}

/// Плитки нагрузки, предложение передачи и таблица специалистов. С `focus` строки показывают, кто ведёт
/// обращения выбранного округа, а у кого их там нет — приглушены.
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
                let mut list = data.inspectors;
                list.sort_by(|a, b| b.open.cmp(&a.open).then(a.id.cmp(&b.id)));
                let average = list.iter().map(|i| i.open).sum::<i64>() as f64 / list.len() as f64;
                let scale = scale_max(list.first().map(|i| i.open).unwrap_or(0));
                view! {
                    <section class="card" style="margin-top:16px" class:is-stale=move || load.loading.get()>
                        <div class="card__head">
                            <h2 class="card__title">"Специалисты"</h2>
                            <span class="card__note">{move || match focus.get() {
                                Some(f) => format!("черта на полосе — среднее по отделу · цифра у имени — открытые в округе «{}»", f.district),
                                None => "черта на полосе — среднее по отделу".to_string(),
                            }}</span>
                        </div>
                        <div class="card__body">
                            <div class="load">
                                <div class="load__h">"Специалист"</div><div class="load__h">"В работе"</div><div class="load__h r"></div>
                                <div class="load__h r">"Срочные"</div><div class="load__h r">"До 5 дней"</div><div class="load__h r">"Выезды, 7 дн."</div>
                                {list.into_iter().map(|i| {
                                    let id = i.id;
                                    let is_open = move || opened.get() == Some(id);
                                    let visits_class = if i.visits_7d > 0 { "r secondary" } else { "r muted" };
                                    let in_focus = move || focus.with(|f| f.as_ref().map(|f| f.open.iter().find(|(who, _)| *who == id).map_or(0, |(_, n)| *n)));
                                    view! {
                                        // щелчок ловит вся строка; кнопка в первой ячейке — чтобы строка раскрывалась с клавиатуры
                                        <div class="load__row" class:is-dim=move || in_focus() == Some(0)
                                            on:click=move |_| opened.update(|o| *o = if *o == Some(id) { None } else { Some(id) })>
                                            <button class="load__name" aria-expanded=move || is_open().to_string() title="Показать обращения специалиста">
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
                                            <div class=visits_class>
                                                {if i.visits_7d > 0 { format::number(i.visits_7d) } else { "—".to_string() }}
                                            </div>
                                        </div>
                                        <Show when=is_open><div class="load__detail"><InspectorAppeals id=id/></div></Show>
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
