//! Реестр дел жилищного надзора из xlsx: первый лист, ячейки строками.
//!
//! Python читает его через `pd.read_excel(..., header=None, dtype=str)`. Здесь каждая ячейка превращается
//! в ту же строку, что получилась бы там: от этого зависят сумма штрафа, решение и статья.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use calamine::{Data, ExcelDateTime, Reader, SheetType, Xlsx};

use crate::py::number_text;

/// Сколько строк заголовка пропускается в начале листа.
const HEADER_ROWS: usize = 2;

/// Строки, которые pandas при чтении считает пропуском.
const NA_VALUES: [&str; 19] = [
    "", "#N/A", "#N/A N/A", "#NA", "-1.#IND", "-1.#QNAN", "-NaN", "-nan", "1.#IND", "1.#QNAN",
    "<NA>", "N/A", "NA", "NULL", "NaN", "None", "n/a", "nan", "null",
];

/// Строка реестра: ячейки по номеру столбца, пустая — `None`.
pub struct Row(Vec<Option<String>>);

impl Row {
    pub fn get(&self, col: usize) -> Option<&str> {
        self.0.get(col)?.as_deref()
    }
}

/// Строки первого листа после заголовка, до последней строки с данными; пустые строки внутри остаются.
pub fn read(path: &Path) -> Result<Vec<Row>> {
    let wrap = || format!("не удалось прочитать {}", path.display());
    let file = BufReader::new(File::open(path).with_context(wrap)?);
    let mut book: Xlsx<_> = Xlsx::new(file).with_context(wrap)?;
    let sheet = book
        .sheets_metadata()
        .iter()
        .find(|s| s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .ok_or_else(|| anyhow!("в файле {} нет листов", path.display()))?;
    let range = book.worksheet_range(&sheet).with_context(wrap)?;
    let Some((first_row, first_col)) = range.start() else {
        return Ok(Vec::new());
    };
    // диапазон начинается с первой занятой ячейки, а номера строк и столбцов нужны от начала листа
    let (first_row, first_col) = (first_row as usize, first_col as usize);
    let mut rows: Vec<Row> = Vec::new();
    for (i, cells) in range.rows().enumerate() {
        // строка считается занятой, если в ней есть хоть что-то, кроме пустых ячеек и пустых строк текста
        let Some(last) = cells.iter().rposition(|c| {
            !matches!(c, Data::Empty) && !matches!(c, Data::String(s) if s.is_empty())
        }) else {
            continue;
        };
        let mut row = vec![None; first_col];
        row.extend(cells[..=last].iter().map(cell_text));
        rows.resize_with(first_row + i, || Row(Vec::new()));
        rows.push(Row(row));
    }
    Ok(rows.into_iter().skip(HEADER_ROWS).collect())
}

/// Ячейка строкой, как её отдаёт pandas с `dtype=str`.
fn cell_text(cell: &Data) -> Option<String> {
    match cell {
        Data::Empty | Data::Error(_) => None,
        Data::String(s) => (!NA_VALUES.contains(&s.as_str())).then(|| s.clone()),
        Data::Float(x) => Some(number_text(*x)),
        Data::Int(n) => Some(n.to_string()),
        Data::Bool(b) => Some(if *b { "True" } else { "False" }.to_string()),
        Data::DateTime(dt) if dt.is_duration() => Some(duration_text(dt.as_f64())),
        Data::DateTime(dt) => Some(datetime_text(dt)),
        // даты текстом ISO в xlsx почти не встречаются; openpyxl отдал бы их как дату со временем
        Data::DateTimeIso(s) | Data::DurationIso(s) => Some(s.replace('T', " ")),
    }
}

/// Миллисекунды дробной частью секунд, как в `str(datetime)`: «.864000» или ничего.
fn millis_text(ms: u64) -> String {
    if ms == 0 {
        String::new()
    } else {
        format!(".{ms:03}000")
    }
}

/// Ячейка с форматом даты: `str(datetime)` — «2026-01-14 00:00:00». Значение меньше суток openpyxl
/// отдаёт временем без даты: «12:00:00».
fn datetime_text(dt: &ExcelDateTime) -> String {
    let value = dt.as_f64();
    if (0.0..1.0).contains(&value) {
        let ms = (value * 86_400_000.0).round_ties_even() as u64;
        if ms < 86_400_000 {
            let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
            return format!("{h:02}:{m:02}:{s:02}{}", millis_text(ms % 1000));
        }
    }
    let (year, month, day, h, m, s, ms) = dt.to_ymd_hms_milli();
    format!(
        "{year:04}-{month:02}-{day:02} {h:02}:{m:02}:{s:02}{}",
        millis_text(ms.into())
    )
}

/// Ячейка с форматом длительности («[h]:mm:ss»): `str(timedelta)` — «1 day, 12:00:00».
fn duration_text(days: f64) -> String {
    let total_ms = (days * 86_400_000.0).round_ties_even() as i64;
    let (d, ms) = (
        total_ms.div_euclid(86_400_000),
        total_ms.rem_euclid(86_400_000) as u64,
    );
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    let days = match d {
        0 => String::new(),
        1 | -1 => format!("{d} day, "),
        _ => format!("{d} days, "),
    };
    format!("{days}{h}:{m:02}:{s:02}{}", millis_text(ms % 1000))
}

/// Дата дела из ячейки-строки. Python зовёт `pd.to_datetime(..., errors="coerce")`; в реестре это всегда
/// ячейка с форматом даты, то есть строка «ГГГГ-ММ-ДД ЧЧ:ММ:СС». Другие записи дат не разбираются: `None`.
pub fn case_date(text: &str) -> Option<chrono::NaiveDate> {
    let date = text.get(..10)?;
    let digits = |part: &[u8]| part.iter().all(u8::is_ascii_digit);
    let time_ok = match &text.as_bytes()[10..] {
        [] => true,
        [
            b' ' | b'T',
            h1,
            h2,
            b':',
            m1,
            m2,
            b':',
            s1,
            s2,
            fraction @ ..,
        ] => {
            digits(&[*h1, *h2, *m1, *m2, *s1, *s2])
                && matches!(fraction, [] | [b'.', _, ..])
                && digits(fraction.get(1..).unwrap_or_default())
        }
        _ => false,
    };
    crate::files::iso_date(date).filter(|_| time_ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::ExcelDateTimeType;
    use chrono::NaiveDate;

    /// Ответы посчитаны в Python: `str(openpyxl.utils.datetime.from_excel(x))`.
    #[test]
    fn dates_like_openpyxl() {
        let cases = [
            (46036.0, "2026-01-14 00:00:00"),
            (46036.5, "2026-01-14 12:00:00"),
            (46036.75001, "2026-01-14 18:00:00.864000"),
            (45943.541, "2025-10-13 12:59:02.400000"),
            (46036.9999999999, "2026-01-15 00:00:00"),
            (61.0, "1900-03-01 00:00:00"),
            (0.5, "12:00:00"),
            (0.25001, "06:00:00.864000"),
        ];
        for (x, text) in cases {
            let cell = Data::DateTime(ExcelDateTime::new(x, ExcelDateTimeType::DateTime, false));
            assert_eq!(cell_text(&cell).as_deref(), Some(text), "{x}");
        }
        let durations = [
            (1.5, "1 day, 12:00:00"),
            (0.25, "6:00:00"),
            (2.000011574, "2 days, 0:00:01"),
            (0.0000001, "0:00:00.009000"),
            (30.75, "30 days, 18:00:00"),
        ];
        for (x, text) in durations {
            let cell = Data::DateTime(ExcelDateTime::new(x, ExcelDateTimeType::TimeDelta, false));
            assert_eq!(cell_text(&cell).as_deref(), Some(text), "{x}");
        }
    }

    #[test]
    fn cells_like_pandas() {
        assert_eq!(cell_text(&Data::Float(25000.0)).as_deref(), Some("25000"));
        assert_eq!(
            cell_text(&Data::Float(33923.73)).as_deref(),
            Some("33923.73")
        );
        assert_eq!(cell_text(&Data::String("NA".into())), None);
        assert_eq!(cell_text(&Data::String(" ".into())).as_deref(), Some(" "));
        assert_eq!(cell_text(&Data::Bool(true)).as_deref(), Some("True"));
        assert_eq!(cell_text(&Data::Empty), None);
    }

    #[test]
    fn case_dates() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 14);
        assert_eq!(case_date("2026-01-14 00:00:00"), d);
        assert_eq!(case_date("2026-01-14 10:30:00.500000"), d);
        assert_eq!(case_date("2026-01-14"), d);
        for bad in [
            "14.01.2026",
            "12:00:00",
            "2026-01-14 утром",
            "1 day, 12:00:00",
            "",
        ] {
            assert_eq!(case_date(bad), None, "{bad}");
        }
    }
}
