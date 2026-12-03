//! Точка входа интерфейса: общее состояние, оболочка и адреса экранов.
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::components::{Route, Router, Routes};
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

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            {
                provide_app();
                view! {
                    <Shell>
                        <Routes fallback=|| view! { <Stub title="Нет такой страницы"/> }>
                            <Route path=path!("/") view=|| view! { <Stub title="Мой день"/> }/>
                            <Route path=path!("/appeals") view=|| view! { <Stub title="Обращения"/> }/>
                            <Route path=path!("/appeals/:id") view=|| view! { <Stub title="Обращение"/> }/>
                            <Route path=path!("/deadlines") view=|| view! { <Stub title="Сроки"/> }/>
                            <Route path=path!("/visits") view=|| view! { <Stub title="Выезды"/> }/>
                            <Route path=path!("/houses") view=|| view! { <Stub title="Дома"/> }/>
                            <Route path=path!("/houses/:id") view=|| view! { <Stub title="Дом"/> }/>
                            <Route path=path!("/companies") view=|| view! { <Stub title="Управляющие компании"/> }/>
                            <Route path=path!("/companies/:inn") view=|| view! { <Stub title="Компания"/> }/>
                            <Route path=path!("/load") view=|| view! { <Stub title="Нагрузка"/> }/>
                        </Routes>
                    </Shell>
                }
            }
        </Router>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
