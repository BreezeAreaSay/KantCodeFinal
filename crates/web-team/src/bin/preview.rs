//! Предпросмотр экранов «Сроки» и «Нагрузка» в оболочке: trunk serve из папки пакета.
use inspector_web_team::{DeadlinesPage, LoadPage};
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::path;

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
                                <Route path=path!("/") view=|| view! { <Redirect path=routes::LOAD/> }/>
                                <Route path=path!("/deadlines") view=DeadlinesPage/>
                                <Route path=path!("/load") view=LoadPage/>
                            </Routes>
                        </Shell>
                    }
                }
            </Router>
        }
    });
}
