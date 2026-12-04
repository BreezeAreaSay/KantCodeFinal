//! Точка входа интерфейса: общее состояние, оболочка и адреса экранов.
use inspector_web_appeal::AppealPanel;
use inspector_web_home::HomePage;
use inspector_web_queue::{GlobalModals, QueuePanel};
use inspector_web_registry::{CompaniesPage, CompanyPage, HousePage, HousesPage};
use inspector_web_team::{DeadlinesPage, LoadPage};
use inspector_web_ui::ctx::provide_app;
use inspector_web_visits::VisitsPage;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::NavigateOptions;
use leptos_router::components::{Route, Router, Routes};
use leptos_router::hooks::{use_navigate, use_params_map, use_query_map};
use leptos_router::path;

/// Временная заглушка экрана: пока экран не подключён, показывает его название.
#[component]
fn Stub(title: &'static str) -> impl IntoView {
    set_crumbs(move || vec![Crumb::here(title)]);
    let toaster = use_toaster();
    view! {
        <main class="page">
            <div class="page__head"><div><h1 class="page__title">{title}</h1><p class="page__sub">"Экран подключается"</p></div></div>
            <button class="btn" on:click=move |_| toaster.show("Сообщения работают")>"Проверить сообщение"</button>
        </main>
    }
}

/// Окно уже планшета по вертикали: очередь и карточка в нём не помещаются рядом (граница та же, что в `responsive.css`).
fn narrow_screen() -> bool {
    window().inner_width().ok().and_then(|w| w.as_f64()).is_some_and(|w| w <= 900.0)
}

/// «Обращения»: очередь слева, карточка выбранного обращения справа. Номер обращения — в адресе.
#[component]
fn AppealsPage() -> impl IntoView {
    let params = use_params_map();
    let selected = Memo::new(move |_| params.read().get("id").and_then(|v| v.parse::<i64>().ok()));
    let query = use_query_map();
    let navigate = use_navigate();
    let filters = move || query.with(routes::queue_query);
    let on_select = move |(id, replace): (i64, bool)| {
        let query = query.with_untracked(routes::queue_query);
        navigate(&format!("{}{query}", routes::appeal(id)), NavigateOptions { replace, scroll: false, ..Default::default() });
    };
    set_crumbs(move || match selected.get() {
        Some(id) => vec![Crumb::link("Обращения", format!("{}{}", routes::APPEALS, filters())), Crumb::here(format!("№ {id}"))],
        None => vec![Crumb::here("Обращения")],
    });
    // на узком экране очередь и карточка показываются по очереди: открыта карточка — очередь скрыта, и наоборот
    Effect::new(move |_| {
        if selected.get().is_some() && narrow_screen() {
            window().scroll_to_with_x_and_y(0.0, 0.0);
        }
    });
    view! {
        <div class="work" class:has-selection=move || selected.get().is_some()>
            <QueuePanel selected=selected on_select=on_select/>
            <A href=move || format!("{}{}", routes::APPEALS, filters()) attr:class="work__back"><Icon name="chevron-right"/>"К очереди"</A>
            <AppealPanel id=selected/>
        </div>
    }
}

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            {
                provide_app();
                view! {
                    <Shell>
                        <Routes fallback=|| view! { <Stub title="Нет такой страницы"/> }>
                            <Route path=path!("/") view=HomePage/>
                            <Route path=path!("/appeals/:id?") view=AppealsPage/>
                            <Route path=path!("/deadlines") view=DeadlinesPage/>
                            <Route path=path!("/visits") view=VisitsPage/>
                            <Route path=path!("/houses") view=HousesPage/>
                            <Route path=path!("/houses/:id") view=HousePage/>
                            <Route path=path!("/companies") view=CompaniesPage/>
                            <Route path=path!("/companies/:inn") view=CompanyPage/>
                            <Route path=path!("/load") view=LoadPage/>
                        </Routes>
                    </Shell>
                    <GlobalModals/>
                }
            }
        </Router>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
