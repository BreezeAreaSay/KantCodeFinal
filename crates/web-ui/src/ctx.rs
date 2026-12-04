//! Общее состояние рабочего пространства: кто работает, справочники, тема, «хлебные крошки».
use crate::api;
use crate::query::{DataVersion, Query, Toasts, use_query};
use chrono::NaiveDate;
use inspector_dto::{Account, InspectorId, Meta, Role, Severity};
use leptos::prelude::*;
use std::collections::HashMap;

/// Тема оформления. Тёмная — основная.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

impl Theme {
    fn as_str(self) -> &'static str {
        match self {
            Theme::Dark => "dark",
            Theme::Light => "light",
        }
    }
}

/// Звено пути в верхней строке: «Обращения › № 45040». `href` пуст у последнего звена.
#[derive(Clone, Debug, PartialEq)]
pub struct Crumb {
    pub label: String,
    pub href: Option<String>,
}

impl Crumb {
    pub fn link(label: impl Into<String>, href: impl Into<String>) -> Self {
        Crumb { label: label.into(), href: Some(href.into()) }
    }
    pub fn here(label: impl Into<String>) -> Self {
        Crumb { label: label.into(), href: None }
    }
}

/// Состояние, общее для всех экранов. Берётся через [`use_app`].
#[derive(Clone, Copy)]
pub struct App {
    pub account: StoredValue<Option<Account>>,
    /// Справочники и «сегодня» прототипа (`GET /api/meta`).
    pub meta: Query<Meta>,
    /// Специалист, от имени которого работаем. Запоминается в браузере.
    pub inspector: RwSignal<InspectorId>,
    pub theme: RwSignal<Theme>,
    pub crumbs: RwSignal<Vec<Crumb>>,
    pub queue_positions: StoredValue<HashMap<(InspectorId, String), QueuePosition>>,
    /// Открыт ли поиск (Ctrl+K).
    pub search_open: RwSignal<bool>,
    /// Открыто ли окно «Новое обращение» (кнопки есть на нескольких экранах, окно одно).
    pub new_appeal_open: RwSignal<bool>,
    /// Открыто ли окно «Загрузить выгрузку».
    pub import_open: RwSignal<bool>,
}

#[derive(Clone, Copy)]
pub struct QueuePosition {
    pub pages: u32,
    pub scroll_top: i32,
    pub selected: Option<i64>,
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

fn stored(key: &str) -> Option<String> {
    storage().and_then(|s| s.get_item(key).ok().flatten())
}

fn store(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

/// Создаёт общее состояние. Вызывается один раз, в корне приложения, до [`crate::shell::Shell`].
pub fn provide_app() -> App {
    provide_workspace(None)
}

pub fn provide_workspace(account: Option<Account>) -> App {
    provide_context(DataVersion(RwSignal::new(0)));
    provide_context(Toasts(RwSignal::new(Vec::new())));
    let inspector = RwSignal::new(match &account {
        Some(account) => account.inspector_id.unwrap_or(0),
        None => stored("inspector").and_then(|v| v.parse().ok()).unwrap_or(1),
    });
    let theme = RwSignal::new(if stored("theme").as_deref() == Some("light") { Theme::Light } else { Theme::Dark });
    if account.is_none() {
        Effect::new(move |_| store("inspector", &inspector.get().to_string()));
    }
    Effect::new(move |_| {
        let t = theme.get();
        store("theme", t.as_str());
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("data-theme", t.as_str());
        }
    });
    let app = App {
        account: StoredValue::new(account),
        meta: use_query(|| (), |_| async { api::get::<Meta>("/api/meta").await }),
        inspector,
        theme,
        crumbs: RwSignal::new(Vec::new()),
        queue_positions: StoredValue::new(HashMap::new()),
        search_open: RwSignal::new(false),
        new_appeal_open: RwSignal::new(false),
        import_open: RwSignal::new(false),
    };
    provide_context(app);
    app
}

/// Общее состояние рабочего пространства.
pub fn use_app() -> App {
    expect_context::<App>()
}

/// Задать путь в верхней строке. Вызывается в теле экрана; можно передать замыкание, если путь зависит от данных.
pub fn set_crumbs(crumbs: impl Fn() -> Vec<Crumb> + 'static) {
    let app = use_app();
    Effect::new(move |_| app.crumbs.set(crumbs()));
}

impl App {
    pub fn role(self) -> Option<Role> {
        self.account.with_value(|account| account.as_ref().map(|account| account.role))
    }

    pub fn can_edit_appeals(self) -> bool {
        matches!(self.role(), None | Some(Role::Inspector))
    }

    /// «Сегодня» прототипа: приходит с сервера, часы компьютера не используются.
    pub fn today(&self) -> Option<NaiveDate> {
        self.meta.data.with(|m| m.as_ref().map(|m| m.today))
    }

    /// Имя специалиста по номеру: «Инспектор 3». Пока справочник не загружен — то же самое по шаблону.
    pub fn inspector_name(&self, id: InspectorId) -> String {
        self.meta
            .data
            .with(|m| m.as_ref().and_then(|m| m.inspectors.iter().find(|i| i.id == id).map(|i| i.name.clone())))
            .unwrap_or_else(|| format!("Инспектор {id}"))
    }

    /// Подпись тяжести: «авария или угроза жизни».
    pub fn severity_label(&self, severity: Severity) -> String {
        self.meta.data.with(|m| m.as_ref().and_then(|m| m.severity_labels.get(&severity).cloned())).unwrap_or_default()
    }
}

/// Адреса экранов. Ссылки собираются только отсюда, чтобы экраны не расходились.
pub mod routes {
    use chrono::NaiveDate;
    use leptos::prelude::*;
    use leptos_router::hooks::use_location;

    pub const HOME: &str = "/";
    pub const APPEALS: &str = "/appeals";
    pub const DEADLINES: &str = "/deadlines";
    pub const CALENDAR: &str = "/calendar";
    pub const VISITS: &str = "/visits";
    pub const HOUSES: &str = "/houses";
    pub const COMPANIES: &str = "/companies";
    pub const LOAD: &str = "/load";
    pub const INBOX: &str = "/inbox";
    pub const DEPARTMENT_APPEALS: &str = "/department/appeals";

    pub fn here() -> Memo<String> {
        let location = use_location();
        Memo::new(move |_| {
            let path = location.pathname.get();
            let search = location.search.get();
            if search.is_empty() { path } else { format!("{path}?{search}") }
        })
    }

    pub fn queue_query(query: &leptos_router::params::ParamsMap) -> String {
        let fields = ["scope", "urgent", "soon", "uk_waiting", "category"];
        let filters = fields.into_iter().filter_map(|key| query.get_str(key).map(|value| (key, value)))
            .collect::<std::collections::BTreeMap<_, _>>();
        crate::api::query_string(&filters)
    }

    pub fn with_back(href: &str, back: &str) -> String {
        // Кодируем адрес целиком: роутер повторно разбирает параметры при смене фильтров.
        let Ok(back) = window().btoa(back) else { return href.to_string() };
        let separator = if href.contains('?') { '&' } else { '?' };
        let back = String::from(js_sys::encode_uri_component(&back));
        format!("{href}{separator}back={back}")
    }

    /// Подпись ссылки возврата. Принимаем только адреса известных экранов приложения.
    pub fn back_target(code: &str) -> Option<(String, String)> {
        let href = window().atob(code).ok()?;
        let path = href.split('?').next()?;
        let label = match path {
            HOME => "К плану дня".into(),
            APPEALS => "К очереди".into(),
            DEADLINES | CALENDAR => "К календарю".into(),
            VISITS => "К выездам".into(),
            HOUSES => "К списку домов".into(),
            COMPANIES => "К списку УК".into(),
            LOAD => "К нагрузке отдела".into(),
            INBOX => "К входящим".into(),
            DEPARTMENT_APPEALS => "К журналу обращений".into(),
            _ => {
                let (section, id) = path.strip_prefix('/')?.split_once('/')?;
                let id = id.parse::<i64>().ok()?;
                match section {
                    "appeals" => format!("К обращению № {id}"),
                    "houses" => "К дому".into(),
                    "companies" => "К управляющей компании".into(),
                    _ => return None,
                }
            }
        };
        Some((href, label))
    }

    pub fn deadline_day(day: NaiveDate) -> String {
        format!("{DEADLINES}?day={day}")
    }

    pub fn visit_day(day: NaiveDate) -> String {
        format!("{VISITS}?day={day}")
    }

    pub fn appeal(id: i64) -> String {
        format!("/appeals/{id}")
    }
    pub fn house(id: i64) -> String {
        format!("/houses/{id}")
    }
    pub fn company(inn: &str) -> String {
        format!("/companies/{inn}")
    }
}
