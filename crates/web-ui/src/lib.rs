//! Интерфейс: общие компоненты, запросы к серверу, оболочка рабочего пространства.
//!
//! Оформление (переменные, классы, макеты экранов) лежит в `design/`. Здесь — то, что нужно каждому экрану:
//! [`api`] — запросы, [`query`] — загрузка и обновление данных, [`format`] — даты и числа по-русски,
//! [`ui`] и [`chart`] — компоненты с логикой, [`ctx`] — общее состояние (кто работает, справочники),
//! [`shell`] — боковая панель, верхняя строка и поиск.
pub mod api;
pub mod chart;
pub mod ctx;
pub mod format;
pub mod query;
pub mod shell;
pub mod ui;
pub mod visit_notice;

/// Всё, что обычно нужно экрану: `use inspector_web_ui::prelude::*;`
pub mod prelude {
    pub use crate::api::{self, ApiError};
    pub use crate::chart::{BarChart, LineChart, Point};
    pub use crate::ctx::{App, Crumb, routes, set_crumbs, use_app};
    pub use crate::format;
    pub use crate::query::{Mutation, Query, Refresher, Toaster, use_query, use_refresher, use_toaster};
    pub use crate::ui::*;
    pub use crate::visit_notice::TomorrowVisits;
    pub use inspector_dto as dto;
    pub use leptos::prelude::*;
    pub use leptos_router::components::A;
}
