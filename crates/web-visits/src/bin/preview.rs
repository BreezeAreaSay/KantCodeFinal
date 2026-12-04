//! Предпросмотр экрана в оболочке: trunk serve из папки пакета.
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use inspector_web_visits::VisitsPage;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::path;

/// Пустой экран: с него возвращаются на «Выезды», чтобы проверить, что карта убирается и строится заново.
#[component]
fn Away() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Пустой экран")]);
    view! {
        <main class="page">
            <p class="muted">"Пустой экран для проверки ухода с «Выездов» и возврата."</p>
            <p><A href=routes::VISITS attr:class="linkmore">"Вернуться к выездам"</A></p>
        </main>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(|| {
        view! {
            <Router>
                {
                    provide_app();
                    view! {
                        <Shell>
                            <Routes fallback=|| view! { <main class="page"><p class="muted">"Этот экран в предпросмотр не входит"</p></main> }>
                                <Route path=path!("/") view=|| view! { <Redirect path=routes::VISITS/> }/>
                                <Route path=path!("/visits") view=VisitsPage/>
                                <Route path=path!("/away") view=Away/>
                            </Routes>
                        </Shell>
                    }
                }
            </Router>
        }
    });
}
