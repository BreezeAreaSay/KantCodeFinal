//! Справочная часть: дома и управляющие компании.
//!
//! Четыре экрана: список домов и карточка дома ([`houses`]), список компаний и карточка компании ([`companies`]).
//! То, что нужно обоим разделам (поле поиска с запросом в адресе, плашка рейтинга, столбцы по месяцам), — в [`common`].
//! Классы, которых нет в общем оформлении, лежат в `design/styles/screens/registry.css` и начинаются с `reg-`.
pub mod common;
pub mod companies;
pub mod houses;

pub use companies::{CompaniesPage, CompanyPage};
pub use houses::{HousePage, HousesPage};
