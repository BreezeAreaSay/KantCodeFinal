//! Общее состояние рабочего пространства: кто работает, справочники, тема, «хлебные крошки».
use crate::api;
use crate::query::{DataVersion, Query, Toasts, use_query};
use chrono::NaiveDate;
use inspector_dto::{InspectorId, Meta, Severity};
use leptos::prelude::*;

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
    /// Справочники и «сегодня» прототипа (`GET /api/meta`).
    pub meta: Query<Meta>,
    /// Специалист, от имени которого работаем. Запоминается в браузере.
    pub inspector: RwSignal<InspectorId>,
    pub theme: RwSignal<Theme>,
    pub crumbs: RwSignal<Vec<Crumb>>,
    /// Открыт ли поиск (Ctrl+K).
    pub search_open: RwSignal<bool>,
    /// Открыто ли окно «Новое обращение» (кнопки есть на нескольких экранах, окно одно).
    pub new_appeal_open: RwSignal<bool>,
    /// Открыто ли окно «Загрузить выгрузку».
    pub import_open: RwSignal<bool>,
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
    provide_context(DataVersion(RwSignal::new(0)));
    provide_context(Toasts(RwSignal::new(Vec::new())));
    let inspector = RwSignal::new(stored("inspector").and_then(|v| v.parse().ok()).unwrap_or(1));
    let theme = RwSignal::new(if stored("theme").as_deref() == Some("light") { Theme::Light } else { Theme::Dark });
    Effect::new(move |_| store("inspector", &inspector.get().to_string()));
    Effect::new(move |_| {
        let t = theme.get();
        store("theme", t.as_str());
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("data-theme", t.as_str());
        }
    });
    let app = App {
        meta: use_query(|| (), |_| async { api::get::<Meta>("/api/meta").await }),
        inspector,
        theme,
        crumbs: RwSignal::new(Vec::new()),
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
    pub const HOME: &str = "/";
    pub const APPEALS: &str = "/appeals";
    pub const DEADLINES: &str = "/deadlines";
    pub const VISITS: &str = "/visits";
    pub const HOUSES: &str = "/houses";
    pub const COMPANIES: &str = "/companies";
    pub const LOAD: &str = "/load";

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
