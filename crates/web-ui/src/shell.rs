//! Оболочка рабочего пространства: боковая панель, верхняя строка, поиск по Ctrl+K, сообщения.
use crate::api;
use crate::ctx::{Theme, routes, use_app};
use crate::format;
use crate::query::{Toast, Toasts, use_query};
use crate::ui::Icon;
use inspector_dto::{Account, QueueFilters, QueueResponse, Role, SearchQuery, SearchResponse};
use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_location, use_navigate, use_query_map};
use wasm_bindgen::JsCast;

/// Набор значков: вставляется в страницу один раз, значки берутся по `#i-имя`.
const SPRITE: &str = include_str!("../../../design/icons.svg");

#[component]
pub fn IconSprite() -> impl IntoView {
    view! { <div inner_html=SPRITE style="display:none"></div> }
}

/// Оболочка: всё, что вокруг экрана. Экран передаётся внутрь и рисует только своё содержимое.
#[component]
pub fn Shell(children: Children) -> impl IntoView {
    let app = use_app();
    let menu_open = RwSignal::new(false);
    let menu_button = NodeRef::<html::Button>::new();
    let close_menu = move || {
        menu_open.set(false);
        if let Some(button) = menu_button.get_untracked() {
            let _ = button.focus();
        }
    };
    let location = use_location();
    Effect::new(move |_| {
        location.pathname.track();
        menu_open.set(false);
    });
    let handle = window_event_listener(ev::keydown, move |e| {
        if e.key() == "Escape" && menu_open.get_untracked() && !app.search_open.get_untracked() {
            close_menu();
        }
        if (e.ctrl_key() || e.meta_key()) && matches!(e.key().as_str(), "k" | "K" | "л" | "Л") {
            e.prevent_default();
            app.search_open.set(true);
        }
    });
    let resize = window_event_listener(ev::resize, move |_| {
        if menu_open.get_untracked()
            && window().inner_width().ok().and_then(|width| width.as_f64()).is_some_and(|width| width > 900.0)
        {
            menu_open.set(false);
        }
    });
    on_cleanup(move || {
        handle.remove();
        resize.remove();
    });
    view! {
        <IconSprite/>
        <div class="app app--workspace">
            <Show when=move || menu_open.get()>
                <div class="rail-backdrop" on:click=move |_| close_menu()></div>
            </Show>
            <Rail open=menu_open on_close=Callback::new(move |()| close_menu())/>
            <div class="main" inert=move || menu_open.get()>
                <Topbar menu_open=menu_open menu_button=menu_button/>
                {children()}
            </div>
        </div>
        <SearchPalette/>
        <ToastList/>
    }
}

#[component]
fn RailItem(href: &'static str, icon: &'static str, label: &'static str, #[prop(optional)] exact: bool, #[prop(optional)] children: Option<Children>) -> impl IntoView {
    view! {
        <A href=href exact=exact attr:class="rail__item" attr:title=label attr:aria-label=label>
            <Icon name=icon class="icon--l"/>
            <span>{label}</span>
            {children.map(|children| children())}
        </A>
    }
}

#[component]
fn Rail(open: RwSignal<bool>, on_close: Callback<()>) -> impl IntoView {
    let app = use_app();
    let role = app.role();
    let profile = app.account.get_value();
    // срочные у текущего специалиста — число на значке «Обращения»
    let mine = use_query(
        move || app.inspector.get(),
        |id| async move {
            if id == 0 { return Ok(0); }
            let filters = QueueFilters { assignee: Some(id), limit: Some(1), ..Default::default() };
            api::get_with::<QueueResponse, _>("/api/queue", &filters).await.map(|q| q.counts.urgent)
        },
    );
    let urgent = move || mine.data.get().unwrap_or(0);
    let (switching, set_switching) = signal(false);
    let nav = NodeRef::<html::Nav>::new();
    Effect::new(move |_| {
        if open.get() {
            request_animation_frame(move || {
                let first = nav.get_untracked().and_then(|el| el.query_selector("a").ok().flatten());
                if let Some(link) = first.and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok()) {
                    let _ = link.focus();
                }
            });
        } else {
            set_switching.set(false);
        }
    });
    view! {
        <aside id="workspace-menu" class="rail" class:rail--open=move || open.get()>
            <div class="rail__brand">
                <span class="rail__logo"><Icon name="shield-alert" class="icon--l"/></span>
                <b>"Помощник инспектора"</b>
                <button type="button" class="iconbtn rail-close" aria-label="Закрыть меню"
                    on:click=move |_| on_close.run(())>
                    <Icon name="x"/>
                </button>
            </div>
            <nav class="rail__nav" node_ref=nav aria-label="Разделы приложения" on:click=move |e| {
                let target = e.target().and_then(|el| el.dyn_into::<web_sys::Element>().ok());
                if target.and_then(|el| el.closest("a").ok().flatten()).is_some() {
                    open.set(false);
                }
            }>
                <div class="rail__group" role="group" aria-labelledby="nav-work">
                    <p class="rail__label" id="nav-work">"Работа"</p>
                    {match role {
                        Some(Role::Manager) => view! {
                            <RailItem href=routes::HOME icon="users" label="Кабинет руководителя" exact=true/>
                        }.into_any(),
                        Some(Role::Admin) => view! {
                            <RailItem href=routes::HOME icon="shield-alert" label="Администрирование" exact=true/>
                        }.into_any(),
                        _ => view! {
                            <RailItem href=routes::HOME icon="list-checks" label="Мой день" exact=true/>
                            <RailItem href=routes::APPEALS icon="inbox" label="Обращения">
                                {move || (urgent() > 0).then(|| view! { <span class="rail__count" title="Срочных у вас">{urgent()}</span> })}
                            </RailItem>
                            <RailItem href=routes::DEADLINES icon="calendar-clock" label="Сроки"/>
                            <RailItem href=routes::VISITS icon="route" label="Выезды"/>
                        }.into_any(),
                    }}
                </div>
                <div class="rail__group" role="group" aria-labelledby="nav-registry">
                    <p class="rail__label" id="nav-registry">"Реестры"</p>
                    <RailItem href=routes::HOUSES icon="house" label="Дома"/>
                    <RailItem href=routes::COMPANIES icon="building-2" label="Управляющие компании"/>
                </div>
                {(role == Some(Role::Manager)).then(|| view! {
                    <div class="rail__group" role="group" aria-labelledby="nav-team">
                        <p class="rail__label" id="nav-team">"Отдел"</p>
                        <RailItem href=routes::DEPARTMENT_APPEALS icon="inbox" label="Все обращения"/>
                        <RailItem href=routes::LOAD icon="users" label="Нагрузка"/>
                    </div>
                })}
            </nav>
            <span class="spacer"></span>
            {match profile {
                Some(account) => view! { <AccountMenu account=account/> }.into_any(),
                None => view! { <div class="menu-wrap rail__profile">
                <button class="rail__me" title=move || format!("{} — сменить специалиста", app.inspector_name(app.inspector.get()))
                    aria-expanded=move || switching.get().to_string()
                    on:click=move |_| set_switching.update(|o| *o = !*o)>
                    <span class="rail__avatar">{move || format!("И{}", app.inspector.get())}</span>
                    <span>{move || app.inspector_name(app.inspector.get())}</span>
                    <Icon name="chevron-right" class="icon--s"/>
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
                </div> }.into_any(),
            }}
        </aside>
    }
}

#[component]
fn AccountMenu(account: Account) -> impl IntoView {
    let open = RwSignal::new(false);
    let save = crate::query::Mutation::new();
    let short = match account.role {
        Role::Inspector => format!("И{}", account.inspector_id.unwrap_or_default()),
        Role::Manager => "Р".into(),
        Role::Admin => "А".into(),
    };
    let name = account.name;
    let title = name.clone();
    view! {
        <div class="menu-wrap rail__profile">
            <button type="button" class="rail__me" title=title aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|value| *value = !*value)>
                <span class="rail__avatar">{short}</span><span>{name}</span><Icon name="chevron-right" class="icon--s"/>
            </button>
            <Show when=move || open.get()>
                <div class="menu-backdrop" on:click=move |_| open.set(false)></div>
                <div class="menu menu--left menu--up">
                    <div class="menu__label">{account.login.clone()}</div>
                    <button class="menu__item" disabled=move || save.busy.get() on:click=move |_| {
                        save.run(api::post::<(), _>("/api/auth/logout", &()), |_| {
                            let _ = window().location().replace("/login");
                        });
                    }>"Выйти"</button>
                    {move || save.error.get().map(|message| view! { <p class="menu__label" role="alert">{message}</p> })}
                </div>
            </Show>
        </div>
    }
}

#[component]
fn Topbar(menu_open: RwSignal<bool>, menu_button: NodeRef<html::Button>) -> impl IntoView {
    let app = use_app();
    let query = use_query_map();
    let location = use_location();
    let back = move || {
        let query = query.read();
        query.get_str("back").and_then(routes::back_target).map(|(href, label)| {
            let label = if href.split('?').next() == Some(routes::HOME) && app.role() == Some(Role::Manager) {
                "К сводке отдела".into()
            } else { label };
            (href, label, false)
        })
            .or_else(|| {
                location.pathname.with(|path| path.starts_with("/appeals/")).then(|| {
                    if app.role() == Some(Role::Manager) {
                        (routes::DEPARTMENT_APPEALS.into(), "К журналу обращений".into(), true)
                    } else {
                        let query = routes::queue_query(&query);
                        (format!("{}{query}", routes::APPEALS), "К очереди".into(), true)
                    }
                })
            })
    };
    view! {
        <header class="topbar">
            <button type="button" class="iconbtn rail-toggle" node_ref=menu_button aria-label="Меню разделов"
                aria-controls="workspace-menu" aria-expanded=move || menu_open.get().to_string()
                on:click=move |_| menu_open.update(|open| *open = !*open)>
                <Icon name="panel-left" class="icon--l"/>
            </button>
            {move || back().map(|(href, label, compact)| view! {
                <A href=href attr:class=if compact { "topbar__back topbar__back--compact" } else { "topbar__back" }>
                <Icon name="chevron-left"/><span>{label}</span>
                </A>
            })}
            <nav class="crumbs" aria-label="Где вы">
                {move || {
                    let list = app.crumbs.get();
                    let last = list.len().saturating_sub(1);
                    list.into_iter().enumerate().map(|(i, c)| view! {
                        {(i > 0).then(|| view! { <Icon name="chevron-right" class="icon--s"/> })}
                        {match (c.href, i == last) {
                            (Some(href), false) => view! { <A href=href>{c.label}</A> }.into_any(),
                            _ => view! { <b>{c.label}</b> }.into_any(),
                        }}
                    }).collect_view()
                }}
            </nav>
            <span class="spacer"></span>
            <button class="searchbtn" aria-label="Поиск по приложению" on:click=move |_| app.search_open.set(true)>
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
