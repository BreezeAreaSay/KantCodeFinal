//! Приём обращений: разбор ячеек, дат и названий столбцов из файла, адрес дома без квартиры.
//!
//! Перенос чистых функций `core/intake.py` и `house_address` из `api/main.py`. Сами файлы (.csv, .xlsx, .parquet)
//! читает сервер: здесь только то, что не зависит от формата. Договор — docs/api.md, «Загрузка обращений файлом».

use std::sync::LazyLock;

use chrono::NaiveDate;

use crate::pycompat::{PyRegex, int, rx, split_ws, strip};

/// Темы, которые ведёт жилищный надзор; остальные обращения нужны только для истории дома.
pub const MINISTRY_TOPICS: [&str; 6] = [
    "Многоквартирные дома",
    "Содержание многоквартирного дома",
    "Управляющая компания",
    "Теплоснабжение",
    "Горячее водоснабжение",
    "Плата за ЖКУ",
];

/// Столбцы, которые сервер понимает в файле; `description` обязателен.
pub const COLUMNS: [&str; 8] = [
    "description",
    "address",
    "appeal_date",
    "subject",
    "subsubject",
    "municipality",
    "applicant_name",
    "answer",
];

/// Наибольший размер файла.
pub const MAX_BYTES: usize = 50 * 1024 * 1024;
/// Наибольшее число строк с данными.
pub const MAX_ROWS: usize = 20_000;

/// Название столбца без учёта регистра и пробелов: « Applicant  Name » -> «applicant_name».
pub fn column_name(raw: &str) -> String {
    split_ws(&strip(raw).to_lowercase())
        .collect::<Vec<_>>()
        .join("_")
}

/// Расширение имени файла строчными буквами вместе с точкой, как `os.path.splitext(name)[1].lower()`:
/// «Новые.CSV» -> «.csv», «.csv» и «файл» -> «».
pub fn extension(filename: &str) -> String {
    let base = filename.rsplit('/').next().unwrap_or("");
    match base.rfind('.') {
        // точки в самом начале имени расширением не считаются
        Some(dot) if !base[..dot].chars().all(|c| c == '.') => base[dot..].to_lowercase(),
        _ => String::new(),
    }
}

/// Число из ячейки строкой, как `str()` в Python: 27701000.0 из Excel — «27701000», 12.5 — «12.5», NaN — «».
pub fn float_cell(v: f64) -> String {
    if v.is_nan() {
        return String::new();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    if v.fract() == 0.0 {
        return format!("{v:.0}").replacen("-0", "0", usize::from(v == 0.0));
    }
    // самая короткая запись, которая читается обратно в то же число: цифры и порядок берём из записи с «e»
    let sci = format!("{v:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = exp + 1; // сколько цифр стоит до запятой
    if !(-3..=16).contains(&point) {
        let (first, rest) = digits.split_at(1);
        let dot = if rest.is_empty() { "" } else { "." };
        let exp_sign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{first}{dot}{rest}e{exp_sign}{:02}", exp.abs());
    }
    if point <= 0 {
        return format!(
            "{sign}0.{}{digits}",
            "0".repeat(point.unsigned_abs() as usize)
        );
    }
    let point = point as usize;
    if point >= digits.len() {
        return format!("{sign}{digits}{}.0", "0".repeat(point - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..point], &digits[point..])
}

static DATE_ISO: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(\d{4})-(\d{1,2})-(\d{1,2})"));
static DATE_RU: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(\d{1,2})\.(\d{1,2})\.(\d{4})"));

fn ymd(year: &str, month: &str, day: &str) -> Option<NaiveDate> {
    let (year, month, day) = (int(year)?, int(month)?, int(day)?);
    // в Python года 0 нет
    if year == 0 {
        return None;
    }
    NaiveDate::from_ymd_opt(
        i32::try_from(year).ok()?,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    )
}

/// Дата обращения из текста ячейки: «ГГГГ-ММ-ДД» или «ДД.ММ.ГГГГ» в начале строки. Не разобрали — `None`.
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let s = strip(text);
    // похоже на первую запись, но такой даты нет — вторую не пробуем, как и в Python
    if let Some([y, m, d]) = DATE_ISO.groups(s) {
        return ymd(y, m, d);
    }
    let [d, m, y] = DATE_RU.groups(s)?;
    ymd(y, m, d)
}

static APARTMENT_TAIL: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"(?i)[,\s]+(кв|квартира)\b\.?\s*\S+\s*$"));

/// «ул. Гайдара, д. 90, кв. 32» -> «ул. Гайдара, д. 90»: квартира хранится в своём поле, в адресе дома её быть не должно.
pub fn house_address(address: &str) -> String {
    APARTMENT_TAIL.sub(strip(address), "").into_owned()
}

/// Первая непустая строка текста от первого непробельного знака: по ней выбирается разделитель CSV.
fn first_line(text: &str) -> &str {
    let Some(start) = text.find(|c: char| !crate::pycompat::is_space(c)) else {
        return "";
    };
    let line = &text[start..];
    line.split('\n').next().unwrap_or(line)
}

/// Разделитель CSV: «;», если в строке заголовков их больше, чем запятых, иначе «,».
pub fn csv_delimiter(text: &str) -> u8 {
    let head = first_line(text);
    if head.matches(';').count() > head.matches(',').count() {
        b';'
    } else {
        b','
    }
}

/// Верхняя половина Windows-1251 (байты 0x80–0xFF). Байта 0x98 в кодировке нет.
const CP1251_HIGH: [char; 128] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘', '’',
    '“', '”', '•', '–', '—', '\u{fffd}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў', 'ў',
    'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І', 'і', 'ґ',
    'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї', 'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З',
    'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ',
    'Ы', 'Ь', 'Э', 'Ю', 'Я', 'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н',
    'о', 'п', 'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
];

/// Текст CSV из байтов файла: UTF-8 (метка порядка байтов в начале отбрасывается), а если это не UTF-8 —
/// Windows-1251, где несуществующий байт 0x98 становится знаком замены.
pub fn decode_text(data: &[u8]) -> String {
    match std::str::from_utf8(data) {
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text).to_string(),
        Err(_) => data
            .iter()
            .map(|&b| {
                if b < 0x80 {
                    char::from(b)
                } else {
                    CP1251_HIGH[usize::from(b - 0x80)]
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(y, m, d)
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("2026-11-16"), date(2026, 11, 16));
        assert_eq!(parse_date(" 2026-1-5 10:30 "), date(2026, 1, 5));
        assert_eq!(parse_date("15.11.2026"), date(2026, 11, 15));
        assert_eq!(parse_date("5.1.2026 г."), date(2026, 1, 5));
        assert_eq!(parse_date("2026-13-45"), None);
        assert_eq!(parse_date("31.02.2026"), None);
        assert_eq!(parse_date("0000-01-01"), None);
        assert_eq!(parse_date("вчера"), None);
        assert_eq!(parse_date(""), None);
        assert_eq!(parse_date("16/11/2026"), None);
    }

    #[test]
    fn columns_and_extensions() {
        assert_eq!(column_name(" Description "), "description");
        assert_eq!(column_name("Applicant  Name"), "applicant_name");
        assert_eq!(column_name("ADDRESS"), "address");
        assert_eq!(extension("new.CSV"), ".csv");
        assert_eq!(extension("таблица.xlsx"), ".xlsx");
        assert_eq!(extension("архив.tar.gz"), ".gz");
        assert_eq!(extension(".csv"), "");
        assert_eq!(extension("..csv"), "");
        assert_eq!(extension("папка.d/файл"), "");
        assert_eq!(extension("папка/a.parquet"), ".parquet");
        assert_eq!(extension("файл."), ".");
        assert_eq!(extension(""), "");
    }

    #[test]
    fn floats_like_python() {
        // пары (x, str(x)) посчитаны в Python; целые — через int(x)
        for (x, want) in [
            (27701000.0, "27701000"),
            (-3.0, "-3"),
            (0.0, "0"),
            (-0.0, "0"),
            (1e20, "100000000000000000000"),
            (12.5, "12.5"),
            (-0.5, "-0.5"),
            (0.1, "0.1"),
            (0.0001, "0.0001"),
            (0.00001234, "1.234e-05"),
            (0.00001, "1e-05"),
            (1234567.125, "1234567.125"),
            (1.5e-7, "1.5e-07"),
            (123456789012345.6, "123456789012345.6"),
            (1e-320, "1e-320"),
        ] {
            assert_eq!(float_cell(x), want, "{x:e}");
        }
        assert_eq!(float_cell(f64::NAN), "");
    }

    #[test]
    fn apartment_is_cut_from_address() {
        assert_eq!(
            house_address("ул. Гайдара, д. 90, кв. 32"),
            "ул. Гайдара, д. 90"
        );
        assert_eq!(
            house_address(" ул. Гайдара, д. 90 КВ 7а "),
            "ул. Гайдара, д. 90"
        );
        assert_eq!(
            house_address("ул. Гайдара, д. 90, квартира № 5"),
            "ул. Гайдара, д. 90, квартира № 5"
        );
        assert_eq!(
            house_address("ул. Гайдара, д. 90, квартира 5"),
            "ул. Гайдара, д. 90"
        );
        // «кв» внутри слова и квартира не в конце остаются
        assert_eq!(
            house_address("ул. Гайдара, д. 90, квартал 3"),
            "ул. Гайдара, д. 90, квартал 3"
        );
        assert_eq!(
            house_address("ул. Гайдара, кв. 5, д. 90"),
            "ул. Гайдара, кв. 5, д. 90"
        );
        assert_eq!(house_address("ул. Гайдара, д. 90"), "ул. Гайдара, д. 90");
        assert_eq!(house_address(""), "");
    }

    #[test]
    fn csv_text() {
        assert_eq!(csv_delimiter("a;b;c,d\n1,2,3,4"), b';');
        assert_eq!(csv_delimiter("\n\n  a,b;c\n1;2;3"), b',');
        assert_eq!(csv_delimiter(""), b',');
        assert_eq!(decode_text(b"\xef\xbb\xbfdescription"), "description");
        assert_eq!(decode_text("текст".as_bytes()), "текст");
        // «Привет, № 5» в Windows-1251
        assert_eq!(
            decode_text(b"\xcf\xf0\xe8\xe2\xe5\xf2, \xb9 5 \x98"),
            "Привет, № 5 \u{fffd}"
        );
    }
}
