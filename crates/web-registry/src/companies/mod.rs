//! Управляющие компании: список с поиском по названию или ИНН (`/companies`) и карточка компании (`/companies/:inn`).
mod card;
mod list;

pub use card::CompanyPage;
pub use list::CompaniesPage;
