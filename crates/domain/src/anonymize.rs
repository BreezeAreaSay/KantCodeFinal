//! Обезличивание текста перед письмом в управляющую компанию.
//!
//! Три шага: правила до модели, модель (если есть), правила после. Этот модуль — правила.
//! Номер квартиры не выбрасывается, а вынимается отдельно: он нужен, если проблема в конкретной квартире.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::pycompat::{PyRegex, is_space, rx, strip};

static PHONE: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(
        r"(?:\+7|\b8)[\s\-(]*\d{3}[\s\-)]*\d{3}[\s\-]*\d{2}[\s\-]*\d{2}\b|\b\d{2,3}[-\s]\d{2}[-\s]\d{2}\b",
    )
});
static EMAIL: LazyLock<PyRegex> = LazyLock::new(|| rx(r"[\w.+-]+@[\w-]+\.[\w.-]+"));
// Фамилия Имя Отчество: третье слово с окончанием отчества — так меньше ложных срабатываний на названия улиц
static FIO_FULL: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(
        r"\b[А-ЯЁ][а-яё]+(?:-[А-ЯЁ][а-яё]+)?\s+[А-ЯЁ][а-яё]+\s+[А-ЯЁ][а-яё]+(?:вич|вна|ична|ьич|оглы|кызы)\b",
    )
});
static FIO_INITIALS: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(r"\b[А-ЯЁ][а-яё]+\s+[А-ЯЁ]\.\s?[А-ЯЁ]\.|\b[А-ЯЁ]\.\s?[А-ЯЁ]\.\s?[А-ЯЁ][а-яё]+")
});
static DOCS: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(
        r"(?i)\b\d{4}\s?\d{6}\b|\b\d{3}-\d{3}-\d{3}\s?\d{2}\b|(?:лицев\w+ сч[её]т\w*|л/с)\s*№?\s*\d+",
    )
});
static MASK: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\[скрыто\]"));
static APARTMENT: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"(?i)\b(?:кв\.?|квартир[аеуы]?)\s*№?\s*(\d+[а-я]?)\b"));
static SPACES: LazyLock<PyRegex> = LazyLock::new(|| rx(r"[ \t]{2,}"));
static SPACE_BEFORE_MARK: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\s+([,.;:!?])"));

/// Номер квартиры из текста: «кв. 12» -> «12».
pub fn extract_apartment(text: &str) -> Option<String> {
    APARTMENT.groups(text).map(|[number]| number.to_string())
}

/// Сколько чего убрано из текста. В JSON ключи русские, как в Python, и только для найденного:
/// `{"телефон": 1, "фио": 2}`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    #[serde(rename = "телефон", skip_serializing_if = "is_zero")]
    pub phone: usize,
    #[serde(rename = "почта", skip_serializing_if = "is_zero")]
    pub email: usize,
    /// Паспорт, СНИЛС, лицевой счёт.
    #[serde(rename = "документ", skip_serializing_if = "is_zero")]
    pub document: usize,
    /// ФИО полностью и с инициалами.
    #[serde(rename = "фио", skip_serializing_if = "is_zero")]
    pub fio: usize,
    /// Маркер `[скрыто]` из исходных данных.
    #[serde(rename = "маркер", skip_serializing_if = "is_zero")]
    pub mask: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Found {
    /// Ничего не найдено.
    pub fn is_empty(&self) -> bool {
        *self == Found::default()
    }

    /// Найденное парами «название — сколько», в том же порядке, что ключи JSON.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, usize)> {
        [
            ("телефон", self.phone),
            ("почта", self.email),
            ("документ", self.document),
            ("фио", self.fio),
            ("маркер", self.mask),
        ]
        .into_iter()
        .filter(|&(_, n)| n > 0)
    }
}

/// Результат [`scrub`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scrubbed {
    pub text: String,
    pub found: Found,
    pub apartment: Option<String>,
}

/// Заменяет все вхождения пробелом и возвращает, сколько их было.
fn cut(rx: &PyRegex, text: &mut String) -> usize {
    let (out, hits) = rx.subn(text, " ");
    if hits > 0 {
        *text = out.into_owned();
    }
    hits
}

/// `re.sub(r",\s*(?=[,.])", "", s)`: запятая, после которой сразу идёт запятая или точка, лишняя.
/// В крейте `regex` нет просмотра вперёд, поэтому разбор ручной.
fn drop_dangling_commas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(',') {
        out.push_str(&rest[..i]);
        let after = rest[i + 1..].trim_start_matches(is_space);
        if after.starts_with([',', '.']) {
            rest = after; // запятая и пробелы за ней выброшены; следующая запятая проверяется так же
        } else {
            out.push(',');
            rest = &rest[i + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// Убирает персональные данные. Возвращает очищенный текст и что было найдено.
pub fn scrub(text: &str) -> Scrubbed {
    let mut out = text.to_string();
    let found = Found {
        phone: cut(&PHONE, &mut out),
        email: cut(&EMAIL, &mut out),
        document: cut(&DOCS, &mut out),
        fio: cut(&FIO_FULL, &mut out) + cut(&FIO_INITIALS, &mut out),
        mask: cut(&MASK, &mut out),
    };
    let apartment = extract_apartment(&out);
    let out = APARTMENT.sub(&out, " ");
    let out = SPACES.sub(&out, " ");
    let out = SPACE_BEFORE_MARK.sub_group1(&out);
    let out = drop_dangling_commas(&out);
    Scrubbed {
        text: strip(&out).to_string(),
        found,
        apartment,
    }
}

/// Проверка готового письма: список того, что в нём осталось лишнего. Пустой список — чисто.
pub fn leaks(text: &str, allow_apartment: bool) -> Vec<&'static str> {
    let checks: [(&'static str, &PyRegex); 6] = [
        ("телефон", &PHONE),
        ("почта", &EMAIL),
        ("документ", &DOCS),
        ("ФИО", &FIO_FULL),
        ("ФИО с инициалами", &FIO_INITIALS),
        ("маркер [скрыто]", &MASK),
    ];
    let mut problems: Vec<&'static str> = checks
        .into_iter()
        .filter(|(_, rx)| rx.is_match(text))
        .map(|(name, _)| name)
        .collect();
    if !allow_apartment && APARTMENT.is_match(text) {
        problems.push("номер квартиры");
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangling_commas() {
        assert_eq!(drop_dangling_commas("а, , б"), "а, б");
        assert_eq!(drop_dangling_commas("а,,, б"), "а, б");
        assert_eq!(drop_dangling_commas("а, \n. б"), "а. б");
        assert_eq!(drop_dangling_commas("а, б,"), "а, б,");
        assert_eq!(drop_dangling_commas(",.,"), ".,");
        assert_eq!(drop_dangling_commas(""), "");
    }
}
