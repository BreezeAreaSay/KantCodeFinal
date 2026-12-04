//! Типы запросов и ответов сервера помощника жилищного инспектора.
//!
//! Одни и те же структуры пишет в JSON сервер и разбирает интерфейс. Формат задан прежним сервером
//! (`api/main.py`) и договором `docs/api.md`; здесь только типы, без логики, сети и базы.
//!
//! | Запрос | Параметры или тело | Ответ |
//! | --- | --- | --- |
//! | `GET /api/meta` | — | [`Meta`] |
//! | `GET /api/queue` | [`QueueFilters`] | [`QueueResponse`] |
//! | `GET /api/appeals/{id}` | — | [`AppealDetail`] |
//! | `POST /api/appeals` | [`NewAppealBody`] | [`AppealDetail`] |
//! | `POST /api/appeals/{id}/draft` | [`DraftBody`] | [`Draft`] |
//! | `POST /api/appeals/{id}/events` | [`NewEventBody`] | [`AppealDetail`] |
//! | `GET /api/houses` | [`HouseSearchQuery`] | `Vec<`[`HouseSearchItem`]`>` |
//! | `GET /api/houses/hot` | [`HotHousesQuery`] | `Vec<`[`HotHouseRow`]`>` |
//! | `GET /api/houses/{id}` | — | [`HouseDetail`] |
//! | `GET /api/companies` | [`CompanySearchQuery`] | `Vec<`[`CompanyBrief`]`>` |
//! | `GET /api/companies/{inn}` | — | [`CompanyDetail`] |
//! | `GET /api/deadlines` | [`DeadlinesQuery`] | [`DeadlinesResponse`] |
//! | `GET /api/visits` | [`VisitsQuery`] | [`VisitsResponse`] |
//! | `GET /api/load` | — | [`LoadResponse`] |
//! | `GET /api/load/suggest` | — | [`LoadSuggestion`] |
//! | `POST /api/load/apply` | [`LoadApplyBody`] | [`LoadApplyResponse`] |
//! | `GET /api/overview` | [`OverviewQuery`] | [`Overview`] |
//! | `GET /api/search` | [`SearchQuery`] | [`SearchResponse`] |
//! | `POST /api/import` | [`ImportQuery`], тело — сам файл | [`ImportResponse`] |
//! | `POST /api/admin/today` | [`TodayBody`] | [`TodayResponse`] |
//! | ошибка 400 или 404 | — | [`ErrorBody`] |
//!
//! Даты — [`chrono::NaiveDate`], в JSON это `"ГГГГ-ММ-ДД"`. Поля с пометкой «вторая версия» описаны в конце
//! `docs/api.md`: в ответе они обязательны, ответы прежнего сервера без них не разбираются.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[macro_use]
mod macros;

pub mod admin;
pub mod appeal;
pub mod auth;
pub mod common;
pub mod company;
pub mod deadlines;
pub mod draft;
pub mod events;
pub mod house;
pub mod import;
pub mod load;
pub mod management;
pub mod meta;
pub mod overview;
pub mod queue;
pub mod search;
pub mod visits;

pub use admin::*;
pub use appeal::*;
pub use auth::*;
pub use common::*;
pub use company::*;
pub use deadlines::*;
pub use draft::*;
pub use events::*;
pub use house::*;
pub use import::*;
pub use load::*;
pub use management::*;
pub use meta::*;
pub use overview::*;
pub use queue::*;
pub use search::*;
pub use visits::*;
