//! Короткие тексты для списков: начало обращения в очереди, ответ заявителю в ленте дома.
//!
//! Перенос мелких функций из `api/main.py`. Пробелом считается то же, что в Python (`str.split`, `str.strip`).

use std::borrow::Cow;
use std::sync::LazyLock;

use crate::pycompat::{self, PyRegex, rx};

/// `str.strip()` из Python.
pub fn strip(s: &str) -> &str {
    pycompat::strip(s)
}

/// `str.split()` из Python без аргументов: слова без пустых кусков.
pub fn words(s: &str) -> impl DoubleEndedIterator<Item = &str> {
    pycompat::split_ws(s)
}

/// Текст в одну строку не длиннее `n` знаков: пробелы схлопнуты, обрезанное заканчивается многоточием.
pub fn short(text: &str, n: usize) -> String {
    let text = words(text).collect::<Vec<_>>().join(" ");
    if text.chars().count() <= n {
        return text;
    }
    let head: String = text.chars().take(n.saturating_sub(1)).collect();
    format!("{}…", head.trim_end_matches(pycompat::is_space))
}

static GREETING: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"Уважаем(ый|ая)(\s+[А-ЯЁ][а-яё]+){1,3}\s*[!,.]?\s*"));

/// Ответ заявителю без обращения по имени и отчеству («Уважаемая Анна Петровна!»): в ленте дома оно не нужно.
pub fn without_greeting(answer: &str) -> Cow<'_, str> {
    GREETING.sub(answer, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_like_python() {
        assert_eq!(short("  а \n б\u{1f}в  ", 10), "а б в");
        assert_eq!(short("абвгд", 5), "абвгд");
        assert_eq!(short("абвгде", 5), "абвг…");
        // пробел перед многоточием не остаётся
        assert_eq!(short("абв где", 5), "абв…");
        assert_eq!(short("", 5), "");
        assert_eq!(short("абв", 1), "…");
    }

    #[test]
    fn greeting_is_dropped() {
        assert_eq!(
            without_greeting("Уважаемая Анна Петровна! Сообщаем, что крыша отремонтирована."),
            "Сообщаем, что крыша отремонтирована."
        );
        assert_eq!(
            without_greeting("Уважаемый Иван Иванович Петров,\nВаше обращение рассмотрено."),
            "Ваше обращение рассмотрено."
        );
        // без имени это не обращение к человеку
        assert_eq!(
            without_greeting("Уважаемый заявитель!"),
            "Уважаемый заявитель!"
        );
        assert_eq!(
            without_greeting("Ответ. Уважаемая Анна, спасибо. Уважаемый Пётр!"),
            "Ответ. спасибо. "
        );
    }

    #[test]
    fn python_whitespace() {
        assert_eq!(strip("\u{1c} а б \u{a0}"), "а б");
        assert_eq!(
            words(" а,\tб\u{1d}в ").collect::<Vec<_>>(),
            ["а,", "б", "в"]
        );
    }
}
