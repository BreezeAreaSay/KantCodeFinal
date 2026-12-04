//! Чтение исходных файлов: таблицы CSV и выгрузка обращений в parquet.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use chrono::NaiveDate;
use csv::StringRecord;
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;

use crate::pycompat::strip;

/// Таблица CSV с заголовком: столбцы ищутся по имени, как в `csv.DictReader`.
pub struct Table {
    path: PathBuf,
    columns: HashMap<String, usize>,
    pub rows: Vec<StringRecord>,
}

impl Table {
    pub fn read(path: &Path) -> Result<Table> {
        let wrap = || format!("не удалось прочитать {}", path.display());
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_path(path)
            .with_context(wrap)?;
        let columns = reader
            .headers()
            .with_context(wrap)?
            .iter()
            .enumerate()
            .map(|(i, name)| (name.to_string(), i))
            .collect();
        let rows = reader
            .records()
            .collect::<Result<_, _>>()
            .with_context(wrap)?;
        Ok(Table {
            path: path.to_path_buf(),
            columns,
            rows,
        })
    }

    /// Таблица из файла, которого может не быть: тогда `None`.
    pub fn read_if_exists(path: &Path) -> Result<Option<Table>> {
        path.exists().then(|| Table::read(path)).transpose()
    }

    /// Номера столбцов по именам; ошибка, если какого-то нет.
    pub fn cols<const N: usize>(&self, names: [&str; N]) -> Result<[usize; N]> {
        let mut out = [0; N];
        for (slot, name) in out.iter_mut().zip(names) {
            *slot = self
                .col(name)
                .ok_or_else(|| anyhow!("в файле {} нет столбца «{name}»", self.path.display()))?;
        }
        Ok(out)
    }

    pub fn col(&self, name: &str) -> Option<usize> {
        self.columns.get(name).copied()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Значение столбца в строке; в короткой строке недостающие столбцы пустые.
pub fn field(row: &StringRecord, col: usize) -> &str {
    row.get(col).unwrap_or("")
}

/// Пустая строка — `None`: в Python это `значение or None`.
pub fn non_empty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

/// Дата вида `ГГГГ-ММ-ДД`, строго: так записаны даты во всех наших файлах.
pub fn iso_date(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !(digits(0..4) && digits(5..7) && digits(8..10))
    {
        return None;
    }
    NaiveDate::from_ymd_opt(
        s[0..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    )
}

/// Обращение из выгрузки. Порядок в файле — это будущий номер обращения в базе.
pub struct Appeal {
    pub subject: Option<String>,
    pub subsubject: Option<String>,
    /// Код муниципалитета без пробелов по краям (`mun` в Python).
    pub mun: String,
    pub description: String,
    pub answer: String,
    pub received: NaiveDate,
    pub applicant: Option<String>,
    pub address: String,
    /// Название органа как в файле: самое частое в муниципалитете становится названием территории.
    pub agency: String,
}

const APPEAL_COLUMNS: [&str; 9] = [
    "subject",
    "subsubject",
    "municipality",
    "description",
    "answer",
    "appeal_date",
    "applicant_name",
    "address",
    "agency",
];

/// Читает обращения из parquet: все столбцы — строки.
///
/// Пропусков (null) в датасете нет, а Python на них падает. Здесь пропуск в тексте обращения или дате — ошибка,
/// в теме и заявителе — пусто в базе, в остальных столбцах — пустая строка.
pub fn read_appeals(path: &Path) -> Result<Vec<Appeal>> {
    let wrap = || format!("не удалось прочитать {}", path.display());
    let reader =
        SerializedFileReader::new(File::open(path).with_context(wrap)?).with_context(wrap)?;
    let names: Vec<&str> = reader
        .metadata()
        .file_metadata()
        .schema_descr()
        .root_schema()
        .get_fields()
        .iter()
        .map(|f| f.name())
        .collect();
    let mut cols = [0; APPEAL_COLUMNS.len()];
    for (slot, want) in cols.iter_mut().zip(APPEAL_COLUMNS) {
        *slot = names
            .iter()
            .position(|n| *n == want)
            .ok_or_else(|| anyhow!("в файле {} нет столбца «{want}»", path.display()))?;
    }
    let [
        subject,
        subsubject,
        municipality,
        description,
        answer,
        appeal_date,
        applicant,
        address,
        agency,
    ] = cols;

    let total = usize::try_from(reader.metadata().file_metadata().num_rows()).unwrap_or(0);
    let mut out = Vec::with_capacity(total);
    for (n, row) in reader.get_row_iter(None).with_context(wrap)?.enumerate() {
        let n = n + 1;
        let mut fields = Vec::with_capacity(names.len());
        for (name, value) in row.with_context(wrap)?.into_columns() {
            fields.push(match value {
                Field::Str(s) => Some(s),
                Field::Null => None,
                other => bail!("обращение {n}: в столбце «{name}» не строка, а {other:?}"),
            });
        }
        let mut take = |col: usize| fields.get_mut(col).and_then(Option::take);
        let required = |value: Option<String>, what: &str| {
            value.ok_or_else(|| anyhow!("обращение {n}: нет значения в столбце «{what}»"))
        };
        let date = required(take(appeal_date), "appeal_date")?;
        out.push(Appeal {
            subject: take(subject),
            subsubject: take(subsubject),
            mun: strip(&take(municipality).unwrap_or_default()).to_string(),
            description: required(take(description), "description")?,
            answer: take(answer).unwrap_or_default(),
            received: iso_date(&date)
                .ok_or_else(|| anyhow!("обращение {n}: дата «{date}» не вида ГГГГ-ММ-ДД"))?,
            applicant: take(applicant),
            address: take(address).unwrap_or_default(),
            agency: take(agency).unwrap_or_default(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates_are_strict() {
        assert_eq!(
            iso_date("2026-11-17"),
            NaiveDate::from_ymd_opt(2026, 11, 17)
        );
        for bad in [
            "2026-1-5",
            "2026-02-30",
            "17.11.2026",
            "2026-11-17 00:00:00",
            "",
            "２０２６-11-17",
        ] {
            assert_eq!(iso_date(bad), None, "{bad}");
        }
    }
}
