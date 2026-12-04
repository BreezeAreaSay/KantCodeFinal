//! Загрузка обращений файлом: `.csv`, `.xlsx` или `.parquet`. Файл превращается в строки с известными столбцами,
//! а дальше каждая строка идёт той же дорогой, что и обращение, введённое вручную.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use axum::Json;
use axum::body::{Body as RequestBody, Bytes};
use axum::extract::State;
use calamine::{Data, Reader, Xlsx};
use chrono::{DateTime, Days, NaiveDate, NaiveDateTime};
use inspector_domain::intake::{
    COLUMNS, MAX_BYTES, MAX_ROWS, MINISTRY_TOPICS, column_name, csv_delimiter, decode_text,
    extension, float_cell, house_address, parse_date,
};
use inspector_domain::text::strip;
use inspector_dto::{ImportQuery, ImportResponse};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;

use crate::app::AppState;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::intake::{Batch, DEFAULT_MUNICIPALITY, Incoming, add_appeal};
use crate::params::Query;
use crate::queue::{QUEUE_SQL, queue_rows};
use crate::recompute::recompute;

/// Ячейка таблицы.
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Empty,
    /// Текст; числа и флаги сюда приходят уже строкой, как их записал бы Python.
    Text(String),
    Date(NaiveDate),
    DateTime(NaiveDateTime),
}

impl Cell {
    /// Значение строкой без пробелов по краям; пустая ячейка — «».
    fn text(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(s) => strip(s).to_string(),
            Cell::Date(d) => d.to_string(),
            Cell::DateTime(t) => t.to_string(),
        }
    }

    fn is_blank(&self) -> bool {
        match self {
            Cell::Empty => true,
            Cell::Text(s) => strip(s).is_empty(),
            Cell::Date(_) | Cell::DateTime(_) => false,
        }
    }

    /// Дата обращения: дата из Excel или parquet как есть, из текста — `ГГГГ-ММ-ДД` или `ДД.ММ.ГГГГ`.
    fn date(&self) -> Option<NaiveDate> {
        match self {
            Cell::Empty => None,
            Cell::Text(s) => parse_date(s),
            Cell::Date(d) => Some(*d),
            Cell::DateTime(t) => Some(t.date()),
        }
    }
}

/// Почему файл не принят.
#[derive(Debug, PartialEq)]
enum Refused {
    /// Файл не читается или в нём нет столбца с текстом: код 400.
    Bad(String),
    /// Файл больше, чем сервер принимает за один раз: код 413.
    TooLarge(String),
}

impl From<Refused> for ApiError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Bad(why) => ApiError::bad_request(why),
            Refused::TooLarge(why) => ApiError::too_large(why),
        }
    }
}

fn unreadable(e: impl std::fmt::Display) -> Refused {
    Refused::Bad(format!("Файл не читается: {e}"))
}

fn too_many_rows() -> Refused {
    Refused::TooLarge(format!("В файле больше {MAX_ROWS} строк"))
}

fn flag(b: bool) -> Cell {
    Cell::Text(if b { "True" } else { "False" }.to_string())
}

fn csv_rows(data: &[u8]) -> Result<Vec<Vec<Cell>>, Refused> {
    let text = decode_text(data);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(csv_delimiter(&text))
        .from_reader(text.as_bytes());
    reader
        .records()
        .map(|record| {
            let record = record.map_err(unreadable)?;
            Ok(record.iter().map(|v| Cell::Text(v.to_string())).collect())
        })
        .collect()
}

fn xlsx_rows(data: &[u8]) -> Result<Vec<Vec<Cell>>, Refused> {
    let mut book: Xlsx<_> =
        calamine::open_workbook_from_rs(Cursor::new(data)).map_err(unreadable)?;
    let Some(sheet) = book.worksheet_range_at(0) else {
        return Ok(Vec::new());
    };
    let sheet = sheet.map_err(unreadable)?;
    Ok(sheet
        .rows()
        .map(|row| {
            row.iter()
                .map(|value| match value {
                    Data::Empty => Cell::Empty,
                    Data::String(s) => Cell::Text(s.clone()),
                    Data::Float(f) => Cell::Text(float_cell(*f)),
                    Data::Int(i) => Cell::Text(i.to_string()),
                    Data::Bool(b) => flag(*b),
                    Data::DateTime(t) => t
                        .as_datetime()
                        .map_or_else(|| Cell::Text(float_cell(t.as_f64())), Cell::DateTime),
                    Data::DateTimeIso(s) => s
                        .parse()
                        .map(Cell::DateTime)
                        .or_else(|_| s.parse().map(Cell::Date))
                        .unwrap_or_else(|_| Cell::Text(s.clone())),
                    Data::DurationIso(s) => Cell::Text(s.clone()),
                    Data::Error(e) => Cell::Text(e.to_string()),
                })
                .collect()
        })
        .collect())
}

fn parquet_cell(field: &Field) -> Cell {
    let day = |days: i64| {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1)?;
        if days >= 0 {
            epoch.checked_add_days(Days::new(days.unsigned_abs()))
        } else {
            epoch.checked_sub_days(Days::new(days.unsigned_abs()))
        }
    };
    let moment = |micros: i64| {
        DateTime::from_timestamp_micros(micros).map(|t| Cell::DateTime(t.naive_utc()))
    };
    match field {
        Field::Null => Cell::Empty,
        Field::Str(s) => Cell::Text(s.clone()),
        Field::Bool(b) => flag(*b),
        Field::Byte(v) => Cell::Text(v.to_string()),
        Field::Short(v) => Cell::Text(v.to_string()),
        Field::Int(v) => Cell::Text(v.to_string()),
        Field::Long(v) => Cell::Text(v.to_string()),
        Field::UByte(v) => Cell::Text(v.to_string()),
        Field::UShort(v) => Cell::Text(v.to_string()),
        Field::UInt(v) => Cell::Text(v.to_string()),
        Field::ULong(v) => Cell::Text(v.to_string()),
        Field::Float16(v) => Cell::Text(float_cell(v.to_f64())),
        Field::Float(v) => Cell::Text(float_cell(f64::from(*v))),
        Field::Double(v) => Cell::Text(float_cell(*v)),
        Field::Date(days) => day(i64::from(*days)).map_or(Cell::Empty, Cell::Date),
        Field::TimestampMillis(ms) => ms.checked_mul(1000).and_then(moment).unwrap_or(Cell::Empty),
        Field::TimestampMicros(us) => moment(*us).unwrap_or(Cell::Empty),
        // десятичные числа, время суток, байты и вложенные значения в столбцах обращений не встречаются
        other => Cell::Text(other.to_string()),
    }
}

fn parquet_rows(data: &[u8]) -> Result<Vec<Vec<Cell>>, Refused> {
    let reader = SerializedFileReader::new(Bytes::copy_from_slice(data)).map_err(unreadable)?;
    let file = reader.metadata().file_metadata();
    if file.num_rows() > MAX_ROWS as i64 {
        return Err(too_many_rows());
    }
    // первой строкой идут названия столбцов, как в остальных форматах
    let names = file.schema().get_fields().iter();
    let mut rows = vec![names.map(|f| Cell::Text(f.name().to_string())).collect()];
    for row in reader.get_row_iter(None).map_err(unreadable)? {
        let row = row.map_err(unreadable)?;
        rows.push(
            row.get_column_iter()
                .map(|(_, field)| parquet_cell(field))
                .collect(),
        );
    }
    Ok(rows)
}

/// Таблица из файла: известные столбцы, которые в нём есть, и строки по этим столбцам.
#[derive(Debug, PartialEq)]
struct Table {
    /// Название столбца -> его место в строке.
    index: HashMap<&'static str, usize>,
    rows: Vec<Vec<Cell>>,
}

impl Table {
    fn has(&self, column: &str) -> bool {
        self.index.contains_key(column)
    }

    fn cell<'a>(&self, row: &'a [Cell], column: &str) -> &'a Cell {
        // строка бывает короче заголовка
        self.index
            .get(column)
            .and_then(|&i| row.get(i))
            .unwrap_or(&Cell::Empty)
    }
}

/// Регистр и пробелы в названиях столбцов не важны, лишние столбцы пропускаются, полностью пустые строки не считаются.
fn read_table(filename: &str, data: &[u8]) -> Result<Table, Refused> {
    let reader = match extension(filename).as_str() {
        ".csv" => csv_rows,
        ".xlsx" => xlsx_rows,
        ".parquet" => parquet_rows,
        _ => {
            return Err(Refused::Bad(
                "Формат не поддерживается: нужен файл .csv, .xlsx или .parquet".to_string(),
            ));
        }
    };
    if data.is_empty() {
        return Err(Refused::Bad("Файл пустой".to_string()));
    }
    let no_description =
        || Refused::Bad("В файле нет столбца description с текстом обращения".to_string());
    let mut index: Option<HashMap<&'static str, usize>> = None;
    let mut rows = Vec::new();
    for raw in reader(data)? {
        if raw.iter().all(Cell::is_blank) {
            continue;
        }
        let Some(known) = &index else {
            // первая непустая строка — названия столбцов; при повторе названия действует первый столбец
            let mut found = HashMap::new();
            for (i, name) in raw.iter().enumerate() {
                let name = column_name(&name.text());
                if let Some(&column) = COLUMNS.iter().find(|&&c| c == name) {
                    found.entry(column).or_insert(i);
                }
            }
            if !found.contains_key("description") {
                return Err(no_description());
            }
            index = Some(found);
            continue;
        };
        if rows.len() == MAX_ROWS {
            return Err(too_many_rows());
        }
        // от строки остаются только известные столбцы
        let width = known.values().max().map_or(0, |&i| i + 1);
        let mut raw = raw;
        raw.truncate(width);
        rows.push(raw);
    }
    Ok(Table {
        index: index.ok_or_else(no_description)?,
        rows,
    })
}

/// Строка файла, готовая к записи.
struct Item {
    text: String,
    address: Option<String>,
    applicant: Option<String>,
    received: NaiveDate,
    subject: String,
    topic: String,
    municipality: String,
    answer: String,
}

/// По чему узнаём обращение, которое уже есть в базе: дата, заявитель, адрес без квартиры и текст.
type DupKey = (NaiveDate, String, String, String);

fn dup_key(
    received: NaiveDate,
    applicant: Option<&str>,
    address: Option<&str>,
    text: &str,
) -> DupKey {
    let address = address.filter(|a| !a.is_empty()).map(house_address);
    (
        received,
        strip(applicant.unwrap_or("")).to_string(),
        strip(address.as_deref().unwrap_or("")).to_string(),
        strip(text).to_string(),
    )
}

/// `POST /api/import?filename=...`: тело запроса — сам файл. Загрузка идёт одной транзакцией: либо добавились
/// все подходящие строки, либо ни одной.
pub async fn import_file(
    State(app): State<AppState>,
    q: Query,
    body: RequestBody,
) -> ApiResult<Json<ImportResponse>> {
    let query = ImportQuery {
        filename: q.required_text("filename")?.to_string(),
    };
    let data = axum::body::to_bytes(body, MAX_BYTES)
        .await
        .map_err(|_| ApiError::too_large("Файл больше 50 МБ"))?;
    // разбор большого файла занимает процессор надолго: уносим его из потоков, которые отвечают на запросы
    let table = tokio::task::spawn_blocking(move || read_table(&query.filename, &data))
        .await
        .map_err(|e| ApiError::internal(format!("Разбор файла прерван: {e}")))??;

    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let none_if_empty = |s: String| Some(s).filter(|s| !s.is_empty());
    let items: Vec<Item> = table
        .rows
        .iter()
        .map(|row| Item {
            text: table.cell(row, "description").text(),
            address: none_if_empty(table.cell(row, "address").text()),
            applicant: none_if_empty(table.cell(row, "applicant_name").text()),
            // дата из будущего заменяется на «сегодня»
            received: table
                .cell(row, "appeal_date")
                .date()
                .unwrap_or(today)
                .min(today),
            subject: table.cell(row, "subject").text(),
            topic: table.cell(row, "subsubject").text(),
            municipality: table.cell(row, "municipality").text(),
            answer: table.cell(row, "answer").text(),
        })
        .collect();
    // дубли ищем среди обращений тех же дней: по индексу appeals (received), а не по всей таблице
    let mut days: Vec<NaiveDate> = items
        .iter()
        .filter(|i| !i.text.is_empty())
        .map(|i| i.received)
        .collect();
    days.sort_unstable();
    days.dedup();
    let mut known: HashSet<DupKey> = HashSet::new();
    for o in db::rows(
        &tx,
        "select received, applicant, address, description from appeals where received = any($1)",
        &[&days],
    )
    .await?
    {
        known.insert(dup_key(
            o.try_get("received")?,
            o.try_get("applicant")?,
            o.try_get("address")?,
            o.try_get("description")?,
        ));
    }

    let has_subject = table.has("subject");
    let (mut added, mut opened): (Vec<i64>, Vec<i64>) = (Vec::new(), Vec::new());
    let (mut duplicates, mut no_text) = (0, 0);
    let mut batch = Batch::new(&tx).await?;
    for i in &items {
        if i.text.is_empty() {
            no_text += 1;
            continue;
        }
        if !known.insert(dup_key(
            i.received,
            i.applicant.as_deref(),
            i.address.as_deref(),
            &i.text,
        )) {
            duplicates += 1;
            continue;
        }
        // открывается обращение без ответа по теме жилищного надзора; остальные нужны для истории дома
        let is_open =
            i.answer.is_empty() && (!has_subject || MINISTRY_TOPICS.contains(&i.subject.as_str()));
        let subject = if has_subject {
            Some(i.subject.as_str()).filter(|s| !s.is_empty())
        } else {
            Some("Многоквартирные дома")
        };
        let new = add_appeal(
            &tx,
            &app,
            today,
            Incoming {
                text: &i.text,
                address: i.address.as_deref(),
                house_id: None,
                municipality: Some(i.municipality.as_str())
                    .filter(|m| !m.is_empty())
                    .unwrap_or(DEFAULT_MUNICIPALITY),
                applicant: i.applicant.as_deref(),
                topic: Some(i.topic.as_str()).filter(|t| !t.is_empty()),
                source: "ПОС",
                assignee: None,
                received: Some(i.received),
                subject,
                answer: Some(i.answer.as_str()).filter(|a| !a.is_empty()),
                is_open,
            },
            Some(&mut batch),
        )
        .await?;
        added.push(new.id);
        if is_open {
            opened.push(new.id);
        }
    }
    if !opened.is_empty() {
        recompute(&tx, &app, Some(&opened), today).await?;
    }
    let no_house: i64 = db::one(
        &tx,
        "select count(*) n from appeals a left join houses h on h.id = a.house_id
           where a.id = any($1) and h.houseguid is null",
        &[&added],
    )
    .await?
    .try_get("n")?;
    let top = db::rows(
        &tx,
        &format!(
            "{QUEUE_SQL} where a.id = any($1) order by s.score desc, a.received, a.id limit 5"
        ),
        &[&opened],
    )
    .await?;
    let response = ImportResponse {
        rows: table.rows.len() as i64,
        added: added.len() as i64,
        opened: opened.len() as i64,
        history: (added.len() - opened.len()) as i64,
        duplicates,
        no_text,
        no_house,
        top: queue_rows(&tx, &app, &top).await?,
    };
    tx.commit().await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(table: &Table, column: &str) -> Vec<String> {
        table
            .rows
            .iter()
            .map(|row| table.cell(row, column).text())
            .collect()
    }

    /// Русский текст в Windows-1251: буквы А–я идут подряд с байта 0xC0.
    fn cp1251(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| match c {
                'А'..='я' => (c as u32 - 'А' as u32 + 0xC0) as u8,
                _ => c as u8,
            })
            .collect()
    }

    #[test]
    fn csv_with_semicolons_in_windows_1251() {
        // вторая строка без адреса, между строками пустая; точка с запятой внутри кавычек — часть текста
        let data = cp1251(
            " Description ;ADDRESS;Лишний\r\n\"Текст; 1\";ул. Мира, д. 1;x\r\n;;\r\n  второй  \r\n",
        );
        assert!(std::str::from_utf8(&data).is_err());
        let table = read_table("new.CSV", &data).expect("таблица");
        assert_eq!(texts(&table, "description"), ["Текст; 1", "второй"]);
        assert_eq!(texts(&table, "address"), ["ул. Мира, д. 1", ""]);
        assert!(table.has("address") && !table.has("subject"));
    }

    #[test]
    fn refusals() {
        let bad = |name: &str, data: &[u8]| read_table(name, data).expect_err("отказ");
        assert_eq!(
            bad("new.txt", b"description\nx"),
            Refused::Bad("Формат не поддерживается: нужен файл .csv, .xlsx или .parquet".into())
        );
        assert_eq!(bad("new.csv", b""), Refused::Bad("Файл пустой".into()));
        let no_column = Refused::Bad("В файле нет столбца description с текстом обращения".into());
        assert_eq!(bad("new.csv", b"text,address\nx,y"), no_column);
        assert_eq!(bad("new.csv", b"\n \n"), no_column);
        assert!(
            matches!(bad("new.xlsx", b"not a spreadsheet"), Refused::Bad(why) if why.starts_with("Файл не читается: "))
        );
        assert!(
            matches!(bad("new.parquet", b"description\nx"), Refused::Bad(why) if why.starts_with("Файл не читается: "))
        );
        let mut big = String::from("description\n");
        big.push_str(&"строка\n".repeat(MAX_ROWS));
        assert_eq!(
            read_table("new.csv", big.as_bytes()).map(|t| t.rows.len()),
            Ok(MAX_ROWS)
        );
        big.push_str("ещё одна\n");
        assert_eq!(
            bad("new.csv", big.as_bytes()),
            Refused::TooLarge("В файле больше 20000 строк".into())
        );
    }

    #[test]
    fn duplicates_are_recognised_without_apartment_and_spaces() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 16).expect("дата");
        let in_base = dup_key(day, Some("Иванов"), Some("ул. Мира, д. 1"), "Течёт крыша. ");
        assert_eq!(
            dup_key(
                day,
                Some(" Иванов "),
                Some("ул. Мира, д. 1, кв. 7"),
                " Течёт крыша."
            ),
            in_base
        );
        assert_ne!(
            dup_key(day, None, Some("ул. Мира, д. 1"), "Течёт крыша."),
            in_base
        );
        assert_eq!(
            dup_key(day, None, None, "x"),
            dup_key(day, Some(""), Some(""), "x")
        );
    }

    #[test]
    fn cells() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 14).expect("дата");
        let moment = day.and_hms_opt(10, 30, 0).expect("время");
        assert_eq!(Cell::DateTime(moment).date(), Some(day));
        assert_eq!(Cell::DateTime(moment).text(), "2026-11-14 10:30:00");
        assert_eq!(Cell::Date(day).text(), "2026-11-14");
        assert_eq!(
            Cell::Text(" 15.11.2026 ".into()).date(),
            NaiveDate::from_ymd_opt(2026, 11, 15)
        );
        assert_eq!(Cell::Text("скоро".into()).date(), None);
        assert!(
            Cell::Text(" \t".into()).is_blank()
                && Cell::Empty.is_blank()
                && !Cell::Date(day).is_blank()
        );
    }
}
