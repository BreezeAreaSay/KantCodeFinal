//! Сроки и нагрузка: что истекает у специалиста или отдела и кто сколько ведёт.
mod deadlines;
mod load;

pub use deadlines::DeadlinesPage;
pub use load::{LoadFocus, LoadPage, LoadPanel};
