//! Оболочка рабочего пространства: боковая панель, верхняя строка, поиск по Ctrl+K, сообщения.
use crate::api;
use crate::ctx::{Theme, routes, use_app};
use crate::format;
use crate::query::{Toast, Toasts, use_query};
use crate::ui::Icon;
use inspector_dto::{QueueFilters, QueueResponse, SearchQuery, SearchResponse};
use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_navigate;

/// Набор значков: вставляется в страницу один раз, значки берутся по `#i-имя`.
const SPRITE: &str = include_str!("../../../design/icons.svg");

/// Оболочка: всё, что вокруг экрана. Экран передаётся внутрь и рисует только своё содержимое.
#[component]
pub fn Shell(children: Children) -> impl IntoView {
    let app = use_app();
    let handle = window_event_listener(ev::keydown, move |e| {
        if (e.ctrl_key() || e.meta_key()) && matches!(e.key().as_str(), "k" | "K" | "л" | "Л") {
            e.prevent_default();
            app.search_open.set(true);
        }
    });
    on_cleanup(move || handle.remove());
    view! {
        <div inner_html=SPRITE style="display:none"></div>
        <div class="app">
            <Rail/>
            <div class="main">
                <Topbar/>
                {children()}
            </div>
        </div>
        <SearchPalette/>
        <ToastList/>
    }
}

#[component]
fn RailItem(href: &'static str, icon: &'static str, label: &'static str, #[prop(optional)] exact: bool) -> impl IntoView {
    view! {
        <A href=href exact=exact attr:class="rail__item" attr:title=label attr:aria-label=label>
            <Icon name=icon class="icon--l"/>
        </A>
    }
}

#[component]
fn Rail() -> impl IntoView {
    let app = use_app();
    // срочные у текущего специалиста — число на значке «Обращения»
    let mine = use_query(
        move || app.inspector.get(),
        |id| async move {
            let filters = QueueFilters { assignee: Some(id), limit: Some(1), ..Default::default() };
            api::get_with::<QueueResponse, _>("/api/queue", &filters).await
        },
    );
    let urgent = move || mine.data.with(|d| d.as_ref().map(|q| q.counts.urgent).unwrap_or(0));
    let (switching, set_switching) = signal(false);
    view! {
        <aside class="rail">
            <A href=routes::HOME attr:class="rail__logo" attr:title="Помощник инспектора"><Icon name="shield-alert" class="icon--l"/></A>
            <RailItem href=routes::HOME icon="list-checks" label="Мой день" exact=true/>
            <A href=routes::APPEALS attr:class="rail__item" attr:title="Обращения" attr:aria-label="Обращения">
                <Icon name="inbox" class="icon--l"/>
                {move || (urgent() > 0).then(|| view! { <span class="rail__count" title="Срочных у вас">{urgent()}</span> })}
            </A>
            <RailItem href=routes::DEADLINES icon="calendar-clock" label="Сроки"/>
            <RailItem href=routes::VISITS icon="route" label="Выезды"/>
            <RailItem href=routes::HOUSES icon="house" label="Дома"/>
            <RailItem href=routes::COMPANIES icon="building-2" label="Управляющие компании"/>
            <RailItem href=routes::LOAD icon="users" label="Нагрузка"/>
            <span class="spacer"></span>
            <div class="menu-wrap">
                <button class="rail__me" title=move || format!("{} — сменить специалиста", app.inspector_name(app.inspector.get()))
                    on:click=move |_| set_switching.update(|o| *o = !*o)>
                    {move || format!("И{}", app.inspector.get())}
                </button>
                <Show when=move || switching.get()>
                    <div class="menu-backdrop" on:click=move |_| set_switching.set(false)></div>
                    <div class="menu menu--left menu--up menu--scroll">
                        <div class="menu__label">"Кто работает"</div>
                        {move || app.meta.data.with(|m| m.as_ref().map(|m| m.inspectors.clone()).unwrap_or_default()).into_iter().map(|i| {
                            let id = i.id;
                            view! {
                                <button class="menu__item" aria-selected=move || (app.inspector.get() == id).to_string()
                                    on:click=move |_| { app.inspector.set(id); set_switching.set(false); }>
                                    {i.name}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                </Show>
            </div>
        </aside>
    }
}

#[component]
fn Topbar() -> impl IntoView {
    let app = use_app();
    view! {
        <header class="topbar">
            <nav class="crumbs" aria-label="Где вы">
                <Icon name="panel-left"/>
                <A href=routes::HOME>"Помощник инспектора"</A>
                {move || {
                    let list = app.crumbs.get();
                    let last = list.len().saturating_sub(1);
                    list.into_iter().enumerate().map(|(i, c)| view! {
                        <Icon name="chevron-right" class="icon--s"/>
                        {match (c.href, i == last) {
                            (Some(href), false) => view! { <A href=href>{c.label}</A> }.into_any(),
                            _ => view! { <b>{c.label}</b> }.into_any(),
                        }}
                    }).collect_view()
                }}
            </nav>
            <span class="spacer"></span>
            <button class="searchbtn" on:click=move |_| app.search_open.set(true)>
                <Icon name="search"/><span>"Адрес, номер обращения или УК"</span><span class="kbd">"Ctrl K"</span>
            </button>
            <span class="today">{move || app.today().map(format::date_with_weekday)}</span>
            <button class="iconbtn" title="Светлая или тёмная тема"
                on:click=move |_| app.theme.update(|t| *t = if *t == Theme::Dark { Theme::Light } else { Theme::Dark })>
                {move || if app.theme.get() == Theme::Dark { view! { <Icon name="sun"/> }.into_any() } else { view! { <Icon name="moon"/> }.into_any() }}
            </button>
        </header>
    }
}

/// Строка результата поиска.
#[derive(Clone, Debug, PartialEq)]
struct Hit {
    group: &'static str,
    icon: &'static str,
    title: String,
    small: String,
    href: String,
}

fn hits_of(found: &SearchResponse) -> Vec<Hit> {
    let mut out = Vec::new();
    for a in &found.appeals {
        out.push(Hit {
            group: "Обращения",
            icon: "inbox",
            title: format!("№ {} · {}", a.id, a.problem_label),
            small: format!("{}{} · {}", a.address.clone().unwrap_or_else(|| "адрес не указан".into()), if a.is_open { "" } else { " · закрыто" }, format::date_full(a.received)),
            href: routes::appeal(a.id),
        });
    }
    for h in &found.houses {
        let mut small = h.territory.clone().unwrap_or_default();
        if let Some(uk) = &h.uk_name {
            small = if small.is_empty() { uk.clone() } else { format!("{small} · {uk}") };
        }
        out.push(Hit { group: "Дома", icon: "house", title: h.address.clone(), small, href: routes::house(h.id) });
    }
    for c in &found.companies {
        let mut small = format!("ИНН {}", c.inn);
        if let Some(n) = c.houses_count {
            small.push_str(&format!(" · {}", format::count(i64::from(n), format::HOUSES)));
        }
        out.push(Hit { group: "Управляющие компании", icon: "building-2", title: c.name.clone(), small, href: routes::company(&c.inn) });
    }
    out
}

#[component]
fn SearchPalette() -> impl IntoView {
    let app = use_app();
    let dialog = NodeRef::<html::Dialog>::new();
    let input = NodeRef::<html::Input>::new();
    let (text, set_text) = signal(String::new());
    let (settled, set_settled) = signal(String::new());
    let (active, set_active) = signal(0usize);
    let navigate = use_navigate();

    // запрос уходит, когда печатать перестали
    let seq = StoredValue::new(0u32);
    Effect::new(move |_| {
        let q = text.get().trim().to_string();
        let id = seq.get_value().wrapping_add(1);
        seq.set_value(id);
        spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(180).await;
            if seq.try_get_value() == Some(id) {
                set_settled.try_set(q);
            }
        });
    });
    let found = use_query(
        move || settled.get(),
        |q| async move {
            if q.chars().count() < 2 {
                return Ok(SearchResponse::default());
            }
            api::get_with::<SearchResponse, _>("/api/search", &SearchQuery { q }).await
        },
    );
    let hits = Memo::new(move |_| found.data.with(|d| d.as_ref().map(hits_of).unwrap_or_default()));

    Effect::new(move |_| {
        let Some(d) = dialog.get() else { return };
        if app.search_open.get() {
            if !d.open() {
                let _ = d.show_modal();
            }
            if let Some(i) = input.get_untracked() {
                let _ = i.focus();
                i.select();
            }
        } else if d.open() {
            d.close();
        }
    });

    let go = move |href: String| {
        navigate(&href, Default::default());
        app.search_open.set(false);
        set_text.set(String::new());
    };
    let go_key = go.clone();
    let on_key = move |e: web_sys::KeyboardEvent| {
        let n = hits.with_untracked(|h| h.len());
        match e.key().as_str() {
            "ArrowDown" if n > 0 => {
                e.prevent_default();
                set_active.update(|a| *a = (*a + 1) % n);
            }
            "ArrowUp" if n > 0 => {
                e.prevent_default();
                set_active.update(|a| *a = (*a + n - 1) % n);
            }
            "Enter" => {
                if let Some(hit) = hits.with_untracked(|h| h.get(active.get_untracked()).cloned()) {
                    e.prevent_default();
                    go_key(hit.href);
                }
            }
            _ => {}
        }
    };
    view! {
        <dialog class="palette" node_ref=dialog on:close=move |_| app.search_open.set(false)
            on:click=move |e| {
                let me: Option<web_sys::EventTarget> = dialog.get_untracked().map(|d| d.into());
                if e.target() == me { app.search_open.set(false); }
            }>
            <div class="palette__input">
                <Icon name="search" class="icon--l"/>
                <input node_ref=input type="text" placeholder="Адрес, номер обращения, название или ИНН компании" autocomplete="off"
                    prop:value=move || text.get()
                    on:input=move |e| { set_text.set(event_target_value(&e)); set_active.set(0); }
                    on:keydown=on_key/>
                <span class="kbd">"Esc"</span>
            </div>
            <div class="palette__list">
                {move || {
                    let list = hits.get();
                    if settled.get().chars().count() < 2 {
                        return view! { <div class="palette__empty">"Например: «Киевская 103», «45040», «Дом Плюс»"</div> }.into_any();
                    }
                    if list.is_empty() {
                        let text = if found.loading.get() { "Ищем…" } else { "Ничего не нашлось" };
                        return view! { <div class="palette__empty">{text}</div> }.into_any();
                    }
                    let mut last_group = "";
                    list.into_iter().enumerate().map(|(i, hit)| {
                        let header = (hit.group != last_group).then(|| view! { <div class="palette__group">{hit.group}</div> });
                        last_group = hit.group;
                        let go = go.clone();
                        let href = hit.href.clone();
                        view! {
                            {header}
                            <div class="palette__item" role="option" aria-selected=move || (active.get() == i).to_string()
                                on:pointerenter=move |_| set_active.set(i) on:click=move |_| go(href.clone())>
                                <Icon name=hit.icon/><span>{hit.title}</span><span></span><small>{hit.small}</small>
                            </div>
                        }
                    }).collect_view().into_any()
                }}
            </div>
        </dialog>
    }
}

#[component]
fn ToastList() -> impl IntoView {
    let Toasts(list) = expect_context::<Toasts>();
    view! {
        <div class="toasts" aria-live="polite">
            <For each=move || list.get() key=|t| t.id children=move |t: Toast| view! { <div class="toast"><Icon name="circle-check"/>{t.text}</div> }/>
        </div>
    }
}
