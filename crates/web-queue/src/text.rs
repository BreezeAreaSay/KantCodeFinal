//! Тексты, которых нет в общем `format`: перечень найденных персональных данных.
use std::collections::BTreeMap;

/// «телефон, адрес почты и фамилия с именем»: перечень через запятую с «и» перед последним словом.
pub(crate) fn join_and(parts: &[&str]) -> String {
    match parts {
        [] => String::new(),
        [one] => (*one).to_string(),
        [head @ .., last] => format!("{} и {}", head.join(", "), last),
    }
}

/// Что из персональных данных сервер нашёл в тексте нового обращения — словами для инспектора.
/// Пометки «[скрыто]» на месте уже убранных данных не считаются: показывать там нечего.
pub(crate) fn personal_data_words(found: &BTreeMap<String, i64>) -> Option<String> {
    const NAMES: [(&str, &str); 4] =
        [("телефон", "телефон"), ("почта", "адрес почты"), ("документ", "номер документа или счёта"), ("фио", "фамилия с именем")];
    let parts: Vec<&str> = NAMES.iter().filter(|(key, _)| found.get(*key).is_some_and(|n| *n > 0)).map(|(_, word)| *word).collect();
    (!parts.is_empty()).then(|| join_and(&parts))
}
