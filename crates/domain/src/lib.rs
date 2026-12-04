//! Правила помощника инспектора без базы и сети.
//!
//! Перенос Python-модулей `core/`: поведение сверено с ними на «золотых» наборах
//! (ответы прежней версии на Python в `tests/golden`, сама она из проекта удалена). Имена функций те же, что в Python.
//!
//! - [`address`] — нормализация адресов и сравнение номеров домов;
//! - [`calendar`] — производственный календарь: праздники, переносы, рабочие дни;
//! - [`problems`] — тип проблемы по тексту, правила из `config/problem_types.json`;
//! - [`priority`] — балл обращения и его причины;
//! - [`anonymize`] — обезличивание текста и проверка писем на утечки;
//! - [`letters`] — письма в управляющую компанию и ответы заявителю;
//! - [`route`] — порядок объезда точек;
//! - [`steps`] — строка «почему» в очереди и следующий шаг в карточке обращения;
//! - [`districts`] — округа области, округ обращения и закрепление инспекторов за округами;
//! - [`workload`] — раздача обращений по округам и предложение по перераспределению нагрузки;
//! - [`intake`] — приём обращений: ячейки, даты и столбцы файла, адрес дома без квартиры;
//! - [`text`] — короткие тексты для списков.

pub mod address;
pub mod anonymize;
pub mod calendar;
pub mod districts;
pub mod inbox;
pub mod intake;
pub mod letters;
pub mod priority;
pub mod problems;
mod pycompat;
pub mod route;
pub mod steps;
pub mod text;
pub mod workload;

pub use address::{House, HouseFit};
pub use anonymize::{Found, Scrubbed};
pub use letters::{CitizenAnswer, CitizenKind, Letter, LetterKind, Uk};
pub use priority::{Prescription, Reason, Score, ScoreContext};
pub use problems::{Category, ConfigError, MatchedBy, Problem, ProblemType, ProblemTypes, Request};
pub use route::Route;
