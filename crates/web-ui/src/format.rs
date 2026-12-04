//! Как показывать даты, числа и сроки. Всё по-русски и одинаково на всех экранах.
use chrono::{Datelike, NaiveDate};

const MONTHS_GEN: [&str; 12] =
    ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_SHORT: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
const WEEKDAYS: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];

/// «17.11.2026»
pub fn date_full(d: NaiveDate) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// «17.11» — для плотных строк, где год понятен.
pub fn date_short(d: NaiveDate) -> String {
    d.format("%d.%m").to_string()
}

/// «17 ноября»
pub fn date_words(d: NaiveDate) -> String {
    format!("{} {}", d.day(), MONTHS_GEN[d.month0() as usize])
}

/// «17 ноя» — подписи осей.
pub fn date_axis(d: NaiveDate) -> String {
    format!("{} {}", d.day(), MONTHS_SHORT[d.month0() as usize])
}

/// «вторник»
pub fn weekday(d: NaiveDate) -> &'static str {
    WEEKDAYS[d.weekday().num_days_from_monday() as usize]
}

/// «вторник, 17 ноября»
pub fn date_with_weekday(d: NaiveDate) -> String {
    format!("{}, {}", weekday(d), date_words(d))
}

/// «ноя 2026» по строке «2026-11» — подписи месячных графиков.
pub fn month_label(ym: &str) -> String {
    let mut it = ym.split('-');
    let (y, m) = (it.next().unwrap_or(""), it.next().and_then(|m| m.parse::<usize>().ok()).unwrap_or(1));
    format!("{} {}", MONTHS_SHORT[m.clamp(1, 12) - 1], y)
}

/// Выбор формы слова по числу: `plural(5, APPEALS)` → «обращений».
pub fn plural(n: i64, forms: [&'static str; 3]) -> &'static str {
    let n = n.abs();
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        forms[0]
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        forms[1]
    } else {
        forms[2]
    }
}

/// «21 обращение»
pub fn count(n: i64, forms: [&'static str; 3]) -> String {
    format!("{} {}", number(n), plural(n, forms))
}

pub const APPEALS: [&str; 3] = ["обращение", "обращения", "обращений"];
pub const DAYS: [&str; 3] = ["день", "дня", "дней"];
pub const PEOPLE: [&str; 3] = ["жилец", "жильца", "жильцов"];
pub const VISITS: [&str; 3] = ["выезд", "выезда", "выездов"];
pub const DEADLINES: [&str; 3] = ["срок", "срока", "сроков"];
pub const HOUSES: [&str; 3] = ["дом", "дома", "домов"];
pub const SPECIALISTS: [&str; 3] = ["специалист", "специалиста", "специалистов"];

/// Число с неразрывным пробелом между тысячами: 46 802.
pub fn number(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    if n < 0 { format!("−{out}") } else { out }
}

/// Сумма в рублях: «675 000 ₽».
pub fn money(v: f64) -> String {
    format!("{}\u{a0}₽", number(v.round() as i64))
}

/// Сколько осталось до срока — коротко, для строки очереди: «сегодня», «завтра», «3 дня», «просрочено 2 дня».
pub fn days_left_short(days: i64) -> String {
    match days {
        d if d < 0 => format!("просрочено {}", count(-d, DAYS)),
        0 => "сегодня".into(),
        1 => "завтра".into(),
        d => count(d, DAYS),
    }
}

/// Компактная подпись срока в формате очереди.
pub fn due_phrase(kind: &str, days: i64) -> String {
    let when = match days {
        d if d < 0 => format!("−{} дн.", d.unsigned_abs()),
        0 => "сегодня".into(),
        1 => "завтра".into(),
        d => format!("{d} дн."),
    };
    format!("{kind} · {when}")
}

pub fn reply_phrase(days: i64) -> String { due_phrase("ответ", days) }

/// Дата и полная формулировка срока ответа.
pub fn reply_due_hint(due: NaiveDate, days: i64) -> String {
    format!("ответ заявителю до {} ({})", date_words(due), days_left_short(days))
}

/// Дата и полная формулировка срока организации проверки.
pub fn inspect_due_hint(due: NaiveDate, days: i64) -> String {
    format!("проверку организовать до {} ({})", date_words(due), days_left_short(days))
}

/// Насколько срок горит: от этого зависит цвет плашки срока.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Overdue,
    Hot,
    Soon,
    Calm,
}

pub fn urgency(days: i64) -> Urgency {
    match days {
        d if d < 0 => Urgency::Overdue,
        0..=2 => Urgency::Hot,
        3..=5 => Urgency::Soon,
        _ => Urgency::Calm,
    }
}

/// Название организации для заголовков: без «ООО» и вложенных кавычек, в ёлочках. `ООО "УК "БалтДом"` → «УК БалтДом».
pub fn company_short(name: &str) -> String {
    let mut s = name.replace(['"', '«', '»', '“', '”'], " ");
    for form in ["ООО", "ОАО", "ЗАО", "АО", "МУП", "МП"] {
        if let Some(rest) = s.trim_start().strip_prefix(form)
            && (rest.starts_with(' ') || rest.is_empty())
        {
            s = rest.to_string();
            break;
        }
    }
    format!("«{}»", s.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Адрес для строки списка, как в макетах: без «д.» и с тире в диапазоне домов.
/// «ул. Кирова, д. 57-63» → «ул. Кирова, 57–63».
pub fn address_short(address: &str) -> String {
    let s = address.replace(", д. ", ", ").replace(", д.", ", ");
    let chars: Vec<char> = s.chars().collect();
    let digit_at = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    chars.iter().enumerate().map(|(i, &c)| if c == '-' && digit_at(i.checked_sub(1)) && digit_at(Some(i + 1)) { '–' } else { c }).collect()
}

/// Строка «почему» для списков — короче, чем причина в карточке:
/// «Норматив устранения — 1 сутки, с обращения прошло 28 дней» → «Норматив — 1 сутки, прошло 28 дней».
pub fn brief_short(text: &str) -> String {
    text.replace("Норматив устранения — ", "Норматив — ").replace(", с обращения прошло ", ", прошло ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_numbers() {
        assert_eq!(count(21, APPEALS), "21 обращение");
        assert_eq!(count(3, DAYS), "3 дня");
        assert_eq!(count(11, DAYS), "11 дней");
        assert_eq!(number(46802), "46\u{a0}802");
        assert_eq!(days_left_short(-2), "просрочено 2 дня");
        assert_eq!(reply_phrase(-3), "ответ · −3 дн.");
        assert_eq!(reply_phrase(0), "ответ · сегодня");
        assert_eq!(reply_phrase(1), "ответ · завтра");
        assert_eq!(reply_phrase(2), "ответ · 2 дн.");
        assert_eq!(due_phrase("проверка", 2), "проверка · 2 дн.");
        assert_eq!(due_phrase("проверка", 1), "проверка · завтра");
        assert_eq!(due_phrase("проверка", -3), "проверка · −3 дн.");
        assert_eq!(company_short("ООО \"УК \"БалтДом\""), "«УК БалтДом»");
        assert_eq!(company_short("ООО «УКЛР»"), "«УКЛР»");
        let d = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        assert_eq!(reply_due_hint(d, -3), "ответ заявителю до 17 ноября (просрочено 3 дня)");
        assert_eq!(inspect_due_hint(d, 1), "проверку организовать до 17 ноября (завтра)");
        assert_eq!(date_with_weekday(d), "вторник, 17 ноября");
        assert_eq!(month_label("2026-11"), "ноя 2026");
        assert_eq!(address_short("ул. Кирова, д. 57-63"), "ул. Кирова, 57–63");
        assert_eq!(brief_short("Норматив устранения — 1 сутки, с обращения прошло 28 дней"), "Норматив — 1 сутки, прошло 28 дней");
    }
}
