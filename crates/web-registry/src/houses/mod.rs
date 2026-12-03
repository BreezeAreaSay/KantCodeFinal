//! Дома: список с поиском по адресу (`/houses`) и карточка дома (`/houses/:id`).
mod card;
mod feed;
mod list;

pub use card::HousePage;
pub use list::HousesPage;
