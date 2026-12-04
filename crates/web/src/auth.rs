use dto::{Account, LoginBody, Role, Session};
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::IconSprite;
use leptos::html;

#[component]
pub fn LoginPage(session: Session) -> impl IntoView {
    let login = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let save = Mutation::new();
    let submit = NodeRef::<html::Button>::new();
    let demo_password = StoredValue::new(session.demo_password);
    let choose = Callback::new(move |username: String| {
        login.set(username);
        password.set(demo_password.get_value().unwrap_or_default());
        save.error.set(None);
        if let Some(button) = submit.get_untracked() {
            let _ = button.focus();
        }
    });
    let (staff, inspectors): (Vec<_>, Vec<_>) = session.demo_accounts.into_iter().partition(|account| account.role != Role::Inspector);
    let demo = !staff.is_empty() || !inspectors.is_empty();
    view! {
        <IconSprite/>
        <main class="signin">
            <header class="signin__brand"><span class="rail__logo"><Icon name="shield-alert" class="icon--l"/></span>"Помощник инспектора"</header>
            <div class="signin__grid" class:signin__grid--demo=demo>
                <section class="signin__panel" aria-labelledby="signin-title">
                    <h1 id="signin-title">"Вход в рабочее пространство"</h1>
                    <form class="signin__form" on:submit=move |event| {
                        event.prevent_default();
                        let body = LoginBody { login: login.get_untracked(), password: password.get_untracked() };
                        save.run(async move { api::post::<Account, _>("/api/auth/login", &body).await }, |account| {
                            let location = window().location();
                            if account.role == Role::Inspector && location.pathname().ok().as_deref() != Some("/login") {
                                let _ = location.reload();
                            } else {
                                let _ = location.replace("/");
                            }
                        });
                    }>
                        <label class="field">
                            <span class="field__label">"Логин"</span>
                            <input class="input" type="text" name="username" autocomplete="username" required maxlength="96"
                                prop:value=move || login.get() on:input=move |e| login.set(event_target_value(&e))/>
                        </label>
                        <label class="field">
                            <span class="field__label">"Пароль"</span>
                            <input class="input" type="password" name="password" autocomplete="current-password" required maxlength="256"
                                prop:value=move || password.get() on:input=move |e| password.set(event_target_value(&e))/>
                        </label>
                        {move || save.error.get().map(|message| view! { <p class="signin__error" role="alert">{message}</p> })}
                        <button class="btn btn--primary" type="submit" node_ref=submit disabled=move || save.busy.get()>
                            {move || if save.busy.get() { "Входим…" } else { "Войти" }}
                        </button>
                    </form>
                    <div class="signin__esia">
                        {if session.esia {
                            view! { <a class="btn" href="/api/auth/esia/start" rel="external"><Icon name="shield-alert"/>"Войти через Госуслуги"</a> }.into_any()
                        } else {
                            view! {
                                <button class="btn" type="button" disabled><Icon name="shield-alert"/>"Войти через Госуслуги"</button>
                                <p>"Для этого стенда Госуслуги пока не подключены."</p>
                            }.into_any()
                        }}
                    </div>
                </section>
                {demo.then(|| view! {
                    <aside class="signin__panel signin__demo" aria-label="Тестовые аккаунты">
                        <h2>"Тестовые аккаунты"</h2>
                        <p>"Выберите аккаунт, чтобы заполнить форму входа."</p>
                        <div class="signin__accounts">
                            {staff.into_iter().map(|account| view! { <DemoAccount account=account choose=choose/> }).collect_view()}
                        </div>
                        {(!inspectors.is_empty()).then(|| view! {
                            <details class="signin__inspectors" open>
                                <summary>{format!("Инспекторы · {}", inspectors.len())}</summary>
                                <div class="signin__accounts">
                                    {inspectors.into_iter().map(|account| view! { <DemoAccount account=account choose=choose/> }).collect_view()}
                                </div>
                            </details>
                        })}
                        <p class="signin__demo-password">"Пароль тестовых аккаунтов "<code>{demo_password.get_value()}</code></p>
                    </aside>
                })}
            </div>
        </main>
    }
}

#[component]
fn DemoAccount(account: Account, choose: Callback<String>) -> impl IntoView {
    let username = account.login.clone();
    let icon = match account.role {
        Role::Manager => "users",
        Role::Admin => "shield-alert",
        Role::Inspector => "user-round",
    };
    view! {
        <button class="signin__account" type="button" on:click=move |_| choose.run(username.clone())>
            <Icon name=icon class="icon--l"/>
            <span><b>{account.name}</b><small>{account.login}</small></span>
            <Icon name="chevron-right" class="icon--s"/>
        </button>
    }
}
