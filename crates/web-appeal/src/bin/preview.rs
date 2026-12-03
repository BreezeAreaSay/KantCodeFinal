//! Предпросмотр карточки обращения в оболочке: trunk serve из папки пакета.
//! Слева — заглушка очереди (первые 15 обращений текущего специалиста ссылками), справа — сама карточка.
use dto::{QueueFilters, QueueResponse};
use inspector_web_appeal::AppealPanel;
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::NavigateOptions;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::hooks::{use_navigate, use_params_map};
use leptos_router::path;

#[component]
fn AppealsPreview() -> impl IntoView {
    let app = use_app();
    let params = use_params_map();
    let id = Signal::derive(move || params.read().get("id").and_then(|v| v.parse::<i64>().ok()));
    set_crumbs(move || match id.get() {
        Some(n) => vec![Crumb::link("Обращения", routes::APPEALS), Crumb::here(format!("№ {n}"))],
        None => vec![Crumb::here("Обращения")],
    });
    let queue = use_query(
        move || app.inspector.get(),
        |who| async move {
            let filters = QueueFilters { assignee: Some(who), limit: Some(15), ..Default::default() };
            api::get_with::<QueueResponse, _>("/api/queue", &filters).await
        },
    );
    // обращение не выбрано — открываем первое из очереди, без записи в историю браузера
    let navigate = use_navigate();
    Effect::new(move |_| {
        let first = queue.data.with(|q| q.as_ref().and_then(|q| q.items.first().map(|i| i.id)));
        if let (None, Some(first)) = (id.get(), first) {
            navigate(&routes::appeal(first), NavigateOptions { replace: true, ..Default::default() });
        }
    });
    view! {
        <div class="work">
            <aside class="queue" aria-label="Очередь">
                <div class="queue__head">
                    <div class="queue__title">
                        "Очередь"
                        <small>{move || queue.data.with(|q| q.as_ref().map(|q| format::count(q.total, format::APPEALS)))}</small>
                    </div>
                    <div class="muted">"Заглушка для предпросмотра: первые 15 обращений"</div>
                </div>
                <ul class="queue__list">
                    {move || queue.data.get().map(|q| q.items.into_iter().map(|item| {
                        let item_id = item.id;
                        let due = format::days_left_short(i64::from(item.days_left));
                        let address = item.address.unwrap_or_else(|| "адрес не указан".to_string());
                        view! {
                            <li>
                                <A href=routes::appeal(item_id) attr:class="qrow" attr:aria-current=move || (id.get() == Some(item_id)).then_some("true")>
                                    <div class="qrow__title">
                                        <SeverityDot severity=item.severity.get() label=item.severity_label/>
                                        <span>{item.problem.label}</span>
                                    </div>
                                    <div class="qrow__due">{due}</div>
                                    <div class="qrow__addr">{address}</div>
                                    <div class="qrow__why">{item.brief.text}</div>
                                </A>
                            </li>
                        }
                    }).collect_view())}
                </ul>
            </aside>
            <AppealPanel id=id/>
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
                                <Route path=path!("/") view=|| view! { <Redirect path="/appeals"/> }/>
                                <Route path=path!("/appeals/:id?") view=AppealsPreview/>
                            </Routes>
                        </Shell>
                    }
                }
            </Router>
        }
    });
}
