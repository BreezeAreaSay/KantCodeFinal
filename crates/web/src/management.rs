use dto::{DepartmentAppeals, DepartmentRow, DepartmentStats, TodayBody, TodayResponse};
use inspector_web_ui::prelude::*;
use leptos_router::hooks::use_query_map;
use std::collections::BTreeMap;

#[component]
pub fn ManagerHome() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Кабинет руководителя")]);
    let query = use_query_map();
    let dimension = Memo::new(move |_| match query.read().get_str("by") {
        Some("companies") => "companies",
        Some("inspectors") => "inspectors",
        _ => "districts",
    });
    let stats = use_query(|| (), |_| api::get::<DepartmentStats>("/api/management/stats"));
    view! {
        <main class="page department">
            <div class="page__head">
                <div><h1 class="page__title">"Кабинет руководителя"</h1>
                    <p class="page__sub">"Обращения и работа инспекторов отдела"</p>
                </div>
                <span class="spacer"></span>
                <A href=routes::DEPARTMENT_APPEALS attr:class="btn"><Icon name="inbox"/>"Все обращения"</A>
                <A href=routes::LOAD attr:class="btn btn--primary"><Icon name="users"/>"Нагрузка"</A>
            </div>
            <nav class="department__tabs" aria-label="Разрез статистики">
                {[
                    ("districts", "/", "По районам"),
                    ("companies", "/?by=companies", "По УК"),
                    ("inspectors", "/?by=inspectors", "По инспекторам"),
                ].into_iter().map(|(key, href, label)| view! {
                    <A href=href attr:class=move || if dimension.get() == key { "btn department__tab is-active" } else { "btn department__tab" }>
                        {label}
                    </A>
                }).collect_view()}
            </nav>
            {move || match (stats.data.get(), stats.error.get()) {
                (Some(stats), _) => {
                    let (name, rows) = match dimension.get() {
                        "companies" => ("Управляющая компания", stats.companies),
                        "inspectors" => ("Сотрудник", stats.inspectors),
                        _ => ("Район", stats.districts),
                    };
                    view! { <Statistics name=name rows=rows/> }.into_any()
                }
                (None, Some(error)) => view! { <ErrorBox message=error.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}

#[component]
fn Statistics(name: &'static str, rows: Vec<DepartmentRow>) -> impl IntoView {
    if rows.is_empty() {
        return view! { <div class="card"><EmptyState>"Зафиксированных обращений пока нет"</EmptyState></div> }.into_any();
    }
    let here = routes::here();
    view! {
        <section class="card department__table">
            <table class="table">
                <thead><tr><th scope="col">{name}</th><th class="r" scope="col">"Всего"</th><th class="r" scope="col">"В работе"</th><th class="r" scope="col">"Закрыто"</th></tr></thead>
                <tbody>
                    {rows.into_iter().map(|row| view! {
                        <tr>
                            <td>{match row.company_inn {
                                Some(inn) => view! { <A href=move || routes::with_back(&routes::company(&inn), &here.get()) attr:class="linkmore">{row.name}</A> }.into_any(),
                                None => row.name.into_any(),
                            }}</td>
                            <td class="r num">{format::number(row.total)}</td><td class="r num">{format::number(row.open)}</td><td class="r num">{format::number(row.closed)}</td>
                        </tr>
                    }).collect_view()}
                </tbody>
            </table>
        </section>
    }.into_any()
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

#[component]
pub fn AdminHome() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Администрирование")]);
    let app = use_app();
    let save = Mutation::new();
    let date = RwSignal::new(None);
    let current = move || date.get().or_else(|| app.today());
    view! {
        <main class="page department">
            <div class="page__head"><h1 class="page__title">"Администрирование"</h1></div>
            <section class="card card__body department__settings">
                <h2 class="card__title">"Рабочая дата приложения"</h2>
                <p class="secondary">"При изменении даты сроки и приоритеты открытых обращений пересчитываются."</p>
                <form class="hstack hstack--wrap" on:submit=move |event| {
                    event.prevent_default();
                    let Some(today) = current() else { return };
                    save.run(async move { api::post::<TodayResponse, _>("/api/admin/today", &TodayBody { today }).await }, move |_| {
                        app.meta.refetch();
                        save.toaster.show("Рабочая дата обновлена");
                    });
                }>
                    <input type="date" class="input" aria-label="Рабочая дата" required
                        prop:value=move || current().map(|d| d.to_string()).unwrap_or_default()
                        on:input=move |e| date.set(event_target_value(&e).parse().ok())/>
                    <button class="btn btn--primary" type="submit" disabled=move || save.busy.get()>"Сохранить дату"</button>
                </form>
                {move || save.error.get().map(|message| view! { <ErrorBox message=message/> })}
            </section>
        </main>
    }
}
