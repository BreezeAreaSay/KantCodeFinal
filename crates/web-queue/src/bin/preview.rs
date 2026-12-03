//! Предпросмотр очереди в оболочке: trunk serve из папки пакета. На месте карточки обращения — заглушка.
use inspector_web_queue::{GlobalModals, QueuePanel};
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::NavigateOptions;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::hooks::{use_navigate, use_params_map};
use leptos_router::path;

/// Экран «Обращения», как его соберут целиком: очередь слева, справа — место карточки.
#[component]
fn AppealsPreview() -> impl IntoView {
    let app = use_app();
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
            <section class="detail">
                <div class="detail__in">
                    <header class="detail__head">
                        <div class="detail__over">"Предпросмотр очереди"</div>
                        <h1 class="detail__title" id="preview-selected">
                            {move || match selected.get() {
                                Some(id) => format!("Обращение № {id}"),
                                None => "Обращение не выбрано".to_string(),
                            }}
                        </h1>
                        <div class="detail__meta">"Здесь будет карточка обращения: её пишет другой исполнитель."</div>
                    </header>
                    <div class="hstack">
                        <button class="btn" on:click=move |_| app.import_open.set(true)><Icon name="upload"/>"Загрузить выгрузку"</button>
                        <button class="btn" on:click=move |_| app.new_appeal_open.set(true)><Icon name="plus"/>"Новое обращение"</button>
                    </div>
                </div>
            </section>
        </div>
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
                                <Route path=path!("/") view=|| view! { <Redirect path=routes::APPEALS options=NavigateOptions { replace: true, ..Default::default() }/> }/>
                                <Route path=path!("/appeals/:id?") view=AppealsPreview/>
                            </Routes>
                        </Shell>
                        <GlobalModals/>
                    }
                }
            </Router>
        }
    });
}
