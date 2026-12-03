//! Правила помощника инспектора без базы и сети.
//!
//! Перенос Python-модулей `core/`: поведение сверено с ними на «золотых» наборах
//! (`tools/golden/make_golden.py`, тесты в `tests/`). Имена функций те же, что в Python.
//!
//! - [`address`] — нормализация адресов и сравнение номеров домов;
//! - [`problems`] — тип проблемы по тексту, правила из `config/problem_types.json`;
//! - [`priority`] — балл обращения и его причины;
//! - [`anonymize`] — обезличивание текста и проверка писем на утечки;
//! - [`letters`] — письма в управляющую компанию и ответы заявителю;
//! - [`route`] — порядок объезда точек.

pub mod address;
pub mod anonymize;
pub mod letters;
pub mod priority;
pub mod problems;
mod pycompat;
pub mod route;

pub use address::{House, HouseFit};
pub use anonymize::{Found, Scrubbed};
pub use letters::{CitizenAnswer, CitizenKind, Letter, LetterKind, Uk};
pub use priority::{Prescription, Reason, Score, ScoreContext};
pub use problems::{ConfigError, MatchedBy, Problem, ProblemType, ProblemTypes, Request};
pub use route::Route;
