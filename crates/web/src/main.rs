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
use leptos_router::hooks::{use_navigate, use_params_map};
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

/// «Обращения»: очередь слева, карточка выбранного обращения справа. Номер обращения — в адресе.
#[component]
fn AppealsPage() -> impl IntoView {
    let params = use_params_map();
    let selected = Memo::new(move |_| params.read().get("id").and_then(|v| v.parse::<i64>().ok()));
    let navigate = use_navigate();
    let on_select = move |(id, replace): (i64, bool)| navigate(&routes::appeal(id), NavigateOptions { replace, scroll: false, ..Default::default() });
    set_crumbs(move || match selected.get() {
        Some(id) => vec![Crumb::link("Обращения", routes::APPEALS), Crumb::here(format!("№ {id}"))],
        None => vec![Crumb::here("Обращения")],
    });
    view! {
        <div class="work">
            <QueuePanel selected=selected on_select=on_select/>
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
