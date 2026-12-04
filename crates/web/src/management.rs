use crate::district_shapes::{SHAPES, VIEW_BOX};
use dto::{DepartmentAppeals, DistrictStat, DistrictsResponse};
use inspector_web_team::{LoadFocus, LoadPanel};
use inspector_web_ui::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{use_navigate, use_query_map};
use std::collections::BTreeMap;

/// Что красит карту: обращения за 12 месяцев или открытые сейчас, всё — на 10 тысяч жителей.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Measure {
    Year,
    Open,
}

impl Measure {
    fn count(self, d: &DistrictStat) -> i64 {
        match self {
            Measure::Year => d.year,
            Measure::Open => d.open,
        }
    }

    /// Границы пяти ступеней шкалы, на 10 тыс. жителей.
    fn bins(self) -> [f64; 4] {
        match self {
            Measure::Year => [50.0, 100.0, 200.0, 300.0],
            Measure::Open => [1.0, 2.0, 4.0, 6.0],
        }
    }

    fn per10k(self, d: &DistrictStat) -> f64 {
        if d.population > 0 { self.count(d) as f64 * 10_000.0 / d.population as f64 } else { 0.0 }
    }

    /// Ступень шкалы округа; `None` — обращений из округа в выгрузке нет вовсе.
    fn step(self, d: &DistrictStat) -> Option<usize> {
        (d.total > 0).then(|| {
            let v = self.per10k(d);
            self.bins().iter().filter(|b| v >= **b).count()
        })
    }
}

/// «393,2», «283»: одна цифра после запятой, без «,0».
fn decimal(v: f64) -> String {
    let text = format!("{v:.1}");
    text.strip_suffix(".0").unwrap_or(&text).replace('.', ",")
}

fn manager_href(measure: Measure, district: Option<&str>) -> String {
    let mut params = BTreeMap::new();
    if measure == Measure::Open { params.insert("show", "open".to_string()); }
    if let Some(code) = district { params.insert("district", code.to_string()); }
    format!("{}{}", routes::HOME, api::query_string(&params))
}

#[component]
pub fn ManagerHome() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Кабинет руководителя")]);
    let query = use_query_map();
    let navigate = use_navigate();
    let measure = Memo::new(move |_| if query.read().get_str("show") == Some("open") { Measure::Open } else { Measure::Year });
    let selected = Memo::new(move |_| query.read().get_str("district").map(str::to_string));
    let go = Callback::new(move |(m, district): (Measure, Option<String>)| {
        navigate(&manager_href(m, district.as_deref()), NavigateOptions { replace: true, scroll: false, ..Default::default() });
    });
    let data = use_query(|| (), |_| api::get::<DistrictsResponse>("/api/management/districts"));
    let focus = Signal::derive(move || {
        let code = selected.get()?;
        data.data.with(|d| {
            d.as_ref()?.districts.iter().find(|x| x.code == code).map(|x| LoadFocus {
                district: x.name.clone(),
                open: x.inspectors.iter().map(|i| (i.id, i.open)).collect(),
            })
        })
    });
    view! {
        <main class="page manager">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Кабинет руководителя"</h1>
                    <p class="page__sub">"Где жалуются чаще и кто сколько ведёт"</p>
                </div>
                <span class="spacer"></span>
                <div class="manager__switch" role="group" aria-label="Что показывать на карте">
                    {[(Measure::Year, "За 12 месяцев"), (Measure::Open, "Открытые сейчас")].into_iter().map(|(m, label)| view! {
                        <button type="button" class="btn btn--ghost btn--s" aria-pressed=move || (measure.get() == m).to_string()
                            on:click=move |_| go.run((m, selected.get_untracked()))>{label}</button>
                    }).collect_view()}
                </div>
            </div>
            {move || match (data.data.get(), data.error.get()) {
                (Some(d), _) => view! { <DistrictsMap data=d measure=measure selected=selected go=go/> }.into_any(),
                (None, Some(e)) => view! { <div style="margin-bottom:16px"><ErrorBox message=e.message/></div> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
            <LoadPanel focus=focus/>
        </main>
    }
}

#[component]
fn DistrictsMap(
    data: DistrictsResponse,
    measure: Memo<Measure>,
    selected: Memo<Option<String>>,
    go: Callback<(Measure, Option<String>)>,
) -> impl IntoView {
    let app = use_app();
    let districts = StoredValue::new(data.districts);
    let hover = RwSignal::new(None::<&'static str>);
    let find = move |code: &str| districts.with_value(|list| list.iter().find(|d| d.code == code).cloned());
    let toggle = move |code: &str| {
        let next = (selected.get_untracked().as_deref() != Some(code)).then(|| code.to_string());
        go.run((measure.get_untracked(), next));
    };
    let mut shapes: Vec<_> = SHAPES.iter().collect();
    // мелкие округа поверх крупных: иначе на Пионерский или Янтарный не навести
    shapes.sort_by(|a, b| b.km2.total_cmp(&a.km2));
    let year_total: i64 = districts.with_value(|list| list.iter().map(|d| d.year).sum::<i64>()) + data.unknown_year;
    let population: i64 = districts.with_value(|list| list.iter().map(|d| d.population).sum());
    let (width, height) = VIEW_BOX;
    let note = move || match measure.get() {
        Measure::Year => format!(
            "за 365 дней до {}: {}, {} на 10 тыс. жителей",
            format::date_full(data.today), format::count(year_total, format::APPEALS), decimal(year_total as f64 * 10_000.0 / population as f64)
        ),
        Measure::Open => format!("в работе сейчас: {}", format::count(districts.with_value(|l| l.iter().map(|d| d.open).sum()), format::APPEALS)),
    };
    view! {
        <section class="manager__grid">
            <div class="card">
                <div class="card__head">
                    <h2 class="card__title">{move || match measure.get() {
                        Measure::Year => "Обращения за 12 месяцев на 10 тысяч жителей",
                        Measure::Open => "Открытые обращения на 10 тысяч жителей",
                    }}</h2>
                    <span class="card__note">{note}</span>
                </div>
                <div class="dmap" class:has-selection=move || selected.get().is_some()>
                    <svg viewBox=format!("-6 -6 {} {}", width + 12, height + 12) role="group" aria-label="Карта округов Калининградской области">
                        <defs>
                            <pattern id="dmap-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                                <rect width="6" height="6" style="fill:var(--dmap-none)"/>
                                <line x1="0" y1="0" x2="0" y2="6" style="stroke:var(--dmap-hatch);stroke-width:1.5"/>
                            </pattern>
                        </defs>
                        {shapes.iter().map(|shape| {
                            let code = shape.code;
                            let name = find(code).map(|d| d.full_name).unwrap_or_default();
                            view! {
                                <path d=shape.path tabindex="0" role="button" aria-label=name
                                    class=move || {
                                        let step = find(code).and_then(|d| measure.get().step(&d));
                                        let fill = step.map_or("dmap__d--none".to_string(), |s| format!("dmap__d--{s}"));
                                        let sel = if selected.get().as_deref() == Some(code) { " is-selected" } else { "" };
                                        format!("dmap__d {fill}{sel}")
                                    }
                                    aria-pressed=move || (selected.get().as_deref() == Some(code)).to_string()
                                    on:mouseenter=move |_| hover.set(Some(code))
                                    on:mouseleave=move |_| hover.set(None)
                                    on:focus=move |_| hover.set(Some(code))
                                    on:blur=move |_| hover.set(None)
                                    on:click=move |_| toggle(code)
                                    on:keydown=move |e| if e.key() == "Enter" || e.key() == " " { e.prevent_default(); toggle(code) }/>
                            }
                        }).collect_view()}
                        {SHAPES.iter().filter(|s| s.label).map(|shape| {
                            let name = find(shape.code).map(|d| d.name).unwrap_or_default();
                            view! { <text class="dmap__label" x=shape.x y=shape.y text-anchor="middle">{name}</text> }
                        }).collect_view()}
                    </svg>
                    {move || hover.get().and_then(|code| {
                        let shape = SHAPES.iter().find(|s| s.code == code)?;
                        let d = find(code)?;
                        let m = measure.get();
                        let left = shape.x / (width as f32 + 12.0) * 100.0;
                        let top = shape.y / (height as f32 + 12.0) * 100.0;
                        let empty = d.total == 0;
                        let flip = left > 60.0;
                        Some(view! {
                            <div class="dmap__tip" class:dmap__tip--left=flip style=format!("left:{left:.1}%;top:{top:.1}%")>
                                <b>{d.full_name.clone()}</b>
                                <dl>
                                    <dt>"Жителей"</dt><dd>{format::number(d.population)}</dd>
                                    <dt>"Обращений за 12 мес."</dt><dd>{if empty { "нет данных".to_string() } else { format::number(d.year) }}</dd>
                                    <dt>"На 10 тыс. жителей"</dt><dd>{if empty { "—".to_string() } else { decimal(m.per10k(&d)) }}</dd>
                                    <dt>"Открыто сейчас"</dt><dd>{if empty { "—".to_string() } else { format::number(d.open) }}</dd>
                                    <dt>"Из них срочных"</dt><dd>{if empty { "—".to_string() } else { format::number(d.urgent) }}</dd>
                                </dl>
                                <p>{if empty { "В выгрузке нет обращений из этого округа" } else { "Нажмите, чтобы увидеть, кто ведёт его обращения" }}</p>
                            </div>
                        })
                    })}
                </div>
                <div class="dmap__legend">
                    <span class="muted">"На 10 тыс. жителей:"</span>
                    {move || {
                        let [a, b, c, d] = measure.get().bins().map(decimal);
                        [format!("меньше {a}"), format!("{a}–{b}"), format!("{b}–{c}"), format!("{c}–{d}"), format!("{d} и больше")]
                            .into_iter().enumerate()
                            .map(|(i, label)| view! { <span><i class="dmap__swatch" style=format!("background:var(--dmap-{i})")></i>{label}</span> })
                            .collect_view()
                    }}
                    <span><i class="dmap__swatch dmap__swatch--none"></i>"нет данных"</span>
                </div>
                {move || selected.get().and_then(|code| find(&code)).map(|d| {
                    let who = if d.inspectors.is_empty() {
                        "открытых обращений нет".to_string()
                    } else {
                        // полный список — в таблице специалистов ниже: там у каждого цифра по округу
                        let list: Vec<String> = d.inspectors.iter().take(5).map(|i| format!("{} — {}", app.inspector_name(i.id), i.open)).collect();
                        let rest = d.inspectors.len().saturating_sub(5);
                        let more = if rest > 0 { format!(" и ещё {}", format::count(rest as i64, format::SPECIALISTS)) } else { String::new() };
                        format!("больше всех ведут: {}{more}", list.join(", "))
                    };
                    view! {
                        <div class="manager__focus">
                            <b>{d.full_name.clone()}</b>
                            <span>{format!("открыто {}, срочных {} · {who}", format::number(d.open), format::number(d.urgent))}</span>
                            <button type="button" class="btn btn--s" on:click=move |_| go.run((measure.get_untracked(), None))>"Снять выбор"</button>
                        </div>
                    }
                })}
            </div>
            <div class="card">
                <div class="card__head">
                    <h2 class="card__title">"Округа по порядку"</h2>
                    <span class="card__note">"на 10 тыс. жителей"</span>
                </div>
                <ul class="drank">
                    {move || {
                        let m = measure.get();
                        let mut list = districts.get_value();
                        list.sort_by(|a, b| (a.total == 0).cmp(&(b.total == 0)).then(m.per10k(b).total_cmp(&m.per10k(a))));
                        let max = list.iter().map(|d| m.per10k(d)).fold(0.0, f64::max).max(f64::EPSILON);
                        list.into_iter().map(|d| {
                            let code = d.code.clone();
                            let is_sel = { let code = code.clone(); move || selected.get().as_deref() == Some(code.as_str()) };
                            let value = m.per10k(&d);
                            let empty = d.total == 0;
                            view! {
                                <li><button type="button" aria-pressed=move || is_sel().to_string() on:click=move |_| toggle(&code)
                                    on:mouseenter={ let c = d.code.clone(); move |_| hover.set(SHAPES.iter().find(|s| s.code == c).map(|s| s.code)) }
                                    on:mouseleave=move |_| hover.set(None)>
                                    <span>{d.name.clone()}<span class="muted">{format!(" · {}", format::number(m.count(&d)))}</span></span>
                                    <span class="drank__bar">{(!empty).then(|| view! { <i style=format!("width:{:.1}%", value / max * 100.0)></i> })}</span>
                                    <span class="drank__value">{if empty { view! { <span class="muted">"н/д"</span> }.into_any() } else { decimal(value).into_any() }}</span>
                                </button></li>
                            }
                        }).collect_view()
                    }}
                </ul>
                {(data.unknown_year > 0).then(|| view! {
                    <p class="card__note" style="padding:0 16px 14px">{format!("Без округа за 12 месяцев: {} — адрес и ОКТМО не распознаны", format::count(data.unknown_year, format::APPEALS))}</p>
                })}
            </div>
        </section>
    }
}

fn journal_params(page: u32, open: Option<bool>) -> String {
    let mut params = BTreeMap::new();
    if page > 0 { params.insert("page", page.to_string()); }
    if let Some(open) = open { params.insert("open", open.to_string()); }
    api::query_string(&params)
}

#[component]
pub fn DepartmentJournal() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Все обращения")]);
    let query = use_query_map();
    let selection = Memo::new(move |_| {
        let query = query.read();
        (query.get_str("page").and_then(|v| v.parse::<u32>().ok()).unwrap_or_default(),
         query.get_str("open").and_then(|v| v.parse::<bool>().ok()))
    });
    let here = routes::here();
    let appeals = use_query(move || selection.get(), |(page, open)| async move {
        api::get::<DepartmentAppeals>(&format!("/api/management/appeals{}", journal_params(page, open))).await
    });
    view! {
        <main class="page department">
            <div class="page__head"><div><h1 class="page__title">"Все обращения"</h1><p class="page__sub">"Журнал отдела по дате поступления"</p></div></div>
            <nav class="department__tabs" aria-label="Статус обращения">
                {[(None,"Все"),(Some(true),"В работе"),(Some(false),"Закрытые")].into_iter().map(|(open, label)| view! {
                    <A href=format!("{}{}", routes::DEPARTMENT_APPEALS, journal_params(0, open))
                        attr:class=move || if selection.get().1 == open { "btn department__tab is-active" } else { "btn department__tab" }>{label}</A>
                }).collect_view()}
            </nav>
            {move || match (appeals.data.get(), appeals.error.get()) {
                (Some(data), _) => {
                    let (page, open) = selection.get();
                    let href = move |page| format!("{}{}", routes::DEPARTMENT_APPEALS, journal_params(page, open));
                    view! {
                        <section class="card department__table" class:is-stale=move || appeals.loading.get()>
                            {data.items.is_empty().then(|| view! { <EmptyState>"Обращений на этой странице нет"</EmptyState> })}
                            {(!data.items.is_empty()).then(|| view! {
                                <table class="table">
                                    <thead><tr><th>"Обращение"</th><th>"Поступило"</th><th>"Адрес"</th><th>"Инспектор"</th><th>"Статус"</th></tr></thead>
                                    <tbody>
                                        {data.items.into_iter().map(|item| view! {
                                            <tr>
                                                <td><A href=move || routes::with_back(&routes::appeal(item.id), &here.get()) attr:class="linkmore">
                                                    {format!("№ {} · {}", item.id, item.problem)}
                                                </A></td>
                                                <td class="nowrap">{format::date_full(item.received)}</td>
                                                <td>{item.address.unwrap_or_else(|| "—".into())}</td>
                                                <td>{item.inspector.unwrap_or_else(|| "—".into())}</td>
                                                <td class="nowrap">{if item.open { "В работе" } else { "Закрыто" }}</td>
                                            </tr>
                                        }).collect_view()}
                                    </tbody>
                                </table>
                            })}
                        </section>
                        {(page > 0 || data.more).then(|| view! {
                            <nav class="department__pager" aria-label="Страницы журнала">
                                {page.checked_sub(1).map(|p| view! { <A href=href(p) attr:class="btn">"Назад"</A> })}
                                <span>{format!("Страница {}", u64::from(page) + 1)}</span>
                                {data.more.then(|| view! { <A href=href(page.saturating_add(1)) attr:class="btn">"Далее"</A> })}
                            </nav>
                        })}
                    }.into_any()
                }
                (None, Some(error)) => view! { <ErrorBox message=error.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}
