//! Точка входа интерфейса: общее состояние, оболочка и адреса экранов.
mod auth;
mod district_shapes;
mod inbox;
mod management;

use dto::{Account, Role, Session};
use inspector_web_appeal::AppealPanel;
use inspector_web_home::HomePage;
use inspector_web_queue::{GlobalModals, QueuePanel};
use inspector_web_registry::{CompaniesPage, CompanyPage, HousePage, HousesPage};
use inspector_web_team::{DeadlinesPage, LoadPage};
use inspector_web_ui::ctx::provide_workspace;
use inspector_web_visits::VisitsPage;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::NavigateOptions;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::hooks::{use_navigate, use_params_map, use_query_map};
use leptos_router::path;
use inbox::InboxPage;
use management::{DepartmentJournal, ManagerHome};

/// Временная заглушка экрана: пока экран не подключён, показывает его название.
#[component]
fn Stub(title: &'static str) -> impl IntoView {
    set_crumbs(move || vec![Crumb::here(title)]);
    view! {
        <main class="page">
            <div class="page__head"><h1 class="page__title">{title}</h1></div>
            <A href=routes::HOME attr:class="btn">"На главную"</A>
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
    let app = use_app();
    let params = use_params_map();
    let selected = Memo::new(move |_| params.read().get("id").and_then(|v| v.parse::<i64>().ok()));
    if !app.can_edit_appeals() {
        let manager = app.role() == Some(Role::Manager);
        set_crumbs(move || {
            let mut crumbs = vec![Crumb::link(
                if manager { "Все обращения" } else { "Администрирование" },
                if manager { routes::DEPARTMENT_APPEALS } else { routes::HOME },
            )];
            if let Some(id) = selected.get() { crumbs.push(Crumb::here(format!("№ {id}"))); }
            crumbs
        });
        return view! {
            <Show when=move || selected.get().is_some() fallback=move || view! {
                <Redirect path=if manager { routes::DEPARTMENT_APPEALS } else { routes::HOME }/>
            }>
                <div class="work work--read-only"><AppealPanel id=selected/></div>
            </Show>
        }.into_any();
    }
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
    }.into_any()
}

#[component]
fn Workspace(account: Account) -> impl IntoView {
    let role = account.role;
    provide_workspace(Some(account));
    view! {
        <Shell>
            <Routes fallback=|| view! { <Stub title="Нет такой страницы"/> }>
                <Route path=path!("/") view=move || match role {
                    Role::Inspector => view! { <HomePage/> }.into_any(),
                    Role::Manager => view! { <ManagerHome/> }.into_any(),
                }/>
                <Route path=path!("/login") view=|| view! { <Redirect path=routes::HOME/> }/>
                <Route path=path!("/appeals/:id?") view=AppealsPage/>
                <Route path=path!("/inbox") view=move || if role == Role::Manager {
                    view! { <InboxPage/> }.into_any()
                } else {
                    view! { <Stub title="Входящие доступны администратору отдела"/> }.into_any()
                }/>
                <Route path=path!("/deadlines") view=DeadlinesPage/>
                <Route path=path!("/calendar") view=DeadlinesPage/>
                <Route path=path!("/visits") view=VisitsPage/>
                <Route path=path!("/houses") view=HousesPage/>
                <Route path=path!("/houses/:id") view=HousePage/>
                <Route path=path!("/companies") view=CompaniesPage/>
                <Route path=path!("/companies/:inn") view=CompanyPage/>
                <Route path=path!("/load") view=move || if role == Role::Manager {
                    view! { <LoadPage/> }.into_any()
                } else {
                    view! { <Stub title="Нагрузка доступна администратору отдела"/> }.into_any()
                }/>
                <Route path=path!("/department/appeals") view=move || if role == Role::Manager {
                    view! { <DepartmentJournal/> }.into_any()
                } else {
                    view! { <Stub title="Журнал отдела доступен администратору"/> }.into_any()
                }/>
            </Routes>
        </Shell>
        {(role == Role::Inspector).then(|| view! { <GlobalModals/> })}
    }
}

#[component]
fn SessionGate() -> impl IntoView {
    let session = use_query(|| (), |_| api::get::<Session>("/api/auth/session"));
    view! {
        {move || match (session.data.get(), session.error.get()) {
            (Some(mut session), _) => match session.account.take() {
                Some(account) => view! { <Workspace account=account/> }.into_any(),
                None => view! { <auth::LoginPage session=session/> }.into_any(),
            },
            (None, Some(error)) => view! {
                <main class="signin"><div class="signin__panel">
                    <ErrorBox message=error.message/>
                    <button class="btn" on:click=move |_| session.refetch()>"Повторить"</button>
                </div></main>
            }.into_any(),
            _ => view! { <main class="signin"><Loading text="Проверяем вход…"/></main> }.into_any(),
        }}
    }
}

#[component]
fn App() -> impl IntoView {
    view! { <Router><SessionGate/></Router> }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
