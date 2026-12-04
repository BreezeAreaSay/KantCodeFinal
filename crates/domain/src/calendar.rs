//! Производственный календарь: какие дни рабочие. Данные лежат в config/holidays.json
//! (праздники и переносы по постановлениям Правительства РФ, со ссылками на источники).
//!
//! Правило такое: суббота и воскресенье нерабочие, кроме тех, что объявлены рабочими из-за переноса; будни из
//! `days_off` нерабочие. Года, которого в файле нет, календарь не знает: в нём нерабочие только суббота
//! и воскресенье, как было до календаря.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chrono::{Datelike, NaiveDate, Weekday};
use serde::Deserialize;

/// Запись в файле: день и пояснение. Остальные поля (`moved_from`) нужны человеку, расчёту они не нужны.
#[derive(Debug, Deserialize)]
struct Entry {
    date: NaiveDate,
}

#[derive(Debug, Deserialize)]
struct Year {
    #[serde(default)]
    days_off: Vec<Entry>,
    #[serde(default)]
    working_weekends: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct File {
    years: std::collections::BTreeMap<String, Year>,
}

/// Почему календарь не загрузился.
#[derive(Debug)]
pub enum CalendarError {
    /// Файл не найден ни по `HOLIDAYS`, ни в `config/`.
    NotFound,
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Json(serde_json::Error),
    /// Файл разобран, но запись в нём не годится: дата не из своего года, выходной в списке будней и так далее.
    Invalid(String),
}

impl fmt::Display for CalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalendarError::NotFound => write!(
                f,
                "config/holidays.json не найден: задайте путь в переменной HOLIDAYS"
            ),
            CalendarError::Io { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            CalendarError::Json(e) => write!(f, "производственный календарь не разобран: {e}"),
            CalendarError::Invalid(what) => write!(f, "производственный календарь: {what}"),
        }
    }
}

impl std::error::Error for CalendarError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CalendarError::Io { source, .. } => Some(source),
            CalendarError::Json(e) => Some(e),
            CalendarError::NotFound | CalendarError::Invalid(_) => None,
        }
    }
}

/// Производственный календарь: какие дни нерабочие, кроме обычных субботы и воскресенья.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calendar {
    years: BTreeSet<i32>,
    /// Будни, которые нерабочие.
    days_off: BTreeSet<NaiveDate>,
    /// Суббота или воскресенье, которые рабочие.
    working_weekends: BTreeSet<NaiveDate>,
}

fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

impl Calendar {
    /// Календарь без праздников: нерабочие только суббота и воскресенье.
    pub fn weekends_only() -> Self {
        Self::default()
    }

    /// Календарь из строки с JSON. Ошибочная запись (дата не из своего года, выходной среди будней,
    /// будний день среди рабочих суббот) — ошибка: опечатка в дате иначе молча сдвинула бы сроки.
    pub fn from_json(json: &str) -> Result<Self, CalendarError> {
        let file: File = serde_json::from_str(json).map_err(CalendarError::Json)?;
        let invalid = |what: String| Err(CalendarError::Invalid(what));
        let mut cal = Calendar::default();
        for (key, year) in &file.years {
            let Ok(y) = key.parse::<i32>() else {
                return invalid(format!("«{key}» не год"));
            };
            cal.years.insert(y);
            for e in &year.days_off {
                if e.date.year() != y {
                    return invalid(format!("{} записан в {y} году", e.date));
                }
                if is_weekend(e.date) {
                    return invalid(format!(
                        "{} в days_off, но это и так выходной: перенос записывайте на будний день",
                        e.date
                    ));
                }
                if !cal.days_off.insert(e.date) {
                    return invalid(format!("{} записан дважды", e.date));
                }
            }
            for e in &year.working_weekends {
                if e.date.year() != y {
                    return invalid(format!("{} записан в {y} году", e.date));
                }
                if !is_weekend(e.date) {
                    return invalid(format!("{} в working_weekends, но это будний день", e.date));
                }
                if !cal.working_weekends.insert(e.date) {
                    return invalid(format!("{} записан дважды", e.date));
                }
            }
        }
        Ok(cal)
    }

    /// Календарь из файла.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, CalendarError> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path).map_err(|source| CalendarError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json(&json)
    }

    /// Где лежит файл: переменная окружения `HOLIDAYS`, иначе `config/holidays.json` от текущей папки,
    /// иначе от корня рабочего пространства (вверх от папки пакета при сборке).
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("HOLIDAYS").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(path));
        }
        let rel = Path::new("config").join("holidays.json");
        if rel.is_file() {
            return Some(rel);
        }
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|dir| dir.join(&rel))
            .find(|p| p.is_file())
    }

    /// Календарь из места по умолчанию, см. [`Calendar::default_path`].
    pub fn load_default() -> Result<Self, CalendarError> {
        Self::from_path(Self::default_path().ok_or(CalendarError::NotFound)?)
    }

    /// Есть ли год в файле. Для года без записи нерабочие только суббота и воскресенье.
    pub fn knows_year(&self, year: i32) -> bool {
        self.years.contains(&year)
    }

    /// Годы, записанные в файле.
    pub fn years(&self) -> impl Iterator<Item = i32> + '_ {
        self.years.iter().copied()
    }

    /// Рабочий ли день.
    pub fn is_workday(&self, d: NaiveDate) -> bool {
        if is_weekend(d) {
            self.working_weekends.contains(&d)
        } else {
            !self.days_off.contains(&d)
        }
    }

    /// Дата через `n` рабочих дней после `d`. День `d` не считается; `n <= 0` даёт саму `d`.
    pub fn add_workdays(&self, mut d: NaiveDate, mut n: i32) -> NaiveDate {
        while n > 0 {
            let Some(next) = d.succ_opt() else { break };
            d = next;
            if self.is_workday(d) {
                n -= 1;
            }
        }
        d
    }

    /// Сколько рабочих дней в месяце.
    pub fn workdays_in_month(&self, year: i32, month: u32) -> u32 {
        (1..=31)
            .filter_map(|day| NaiveDate::from_ymd_opt(year, month, day))
            .filter(|&d| self.is_workday(d))
            .count() as u32
    }
}

static CURRENT: OnceLock<Calendar> = OnceLock::new();

/// Запоминает календарь, по которому дальше считаются сроки. Календарь уже запомнен — остаётся прежний.
pub fn install(cal: Calendar) -> &'static Calendar {
    CURRENT.get_or_init(|| cal)
}

/// Проверяет и запоминает календарь из config/holidays.json (или из `HOLIDAYS`). Сервер зовёт это при запуске:
/// плохой файл — отказ запуска с понятным сообщением, а не ошибка посреди запроса.
pub fn init() -> Result<&'static Calendar, CalendarError> {
    if let Some(cal) = CURRENT.get() {
        return Ok(cal);
    }
    Ok(install(Calendar::load_default()?))
}

/// Календарь, по которому считаются сроки. Без вызова [`init`] загружается при первом обращении;
/// файл, который не читается, здесь — паника, поэтому сервер проверяет его заранее.
pub fn current() -> &'static Calendar {
    init().unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        s.parse().expect("дата")
    }

    fn real() -> Calendar {
        Calendar::load_default().expect("config/holidays.json читается")
    }

    #[test]
    fn plain_weekends_without_a_calendar() {
        let cal = Calendar::weekends_only();
        // пятница + 1 = понедельник
        assert_eq!(cal.add_workdays(day("2026-11-13"), 1), day("2026-11-16"));
        assert_eq!(cal.add_workdays(day("2026-11-16"), 0), day("2026-11-16"));
        assert_eq!(cal.add_workdays(day("2026-11-16"), -3), day("2026-11-16"));
        // праздник, которого календарь не знает, обычный день
        assert!(cal.is_workday(day("2026-11-04")));
    }

    /// Новогодние каникулы 2026–2027: 31 декабря (перенос с 4 января) и 1–11 января не считаются.
    #[test]
    fn new_year_holidays() {
        let cal = real();
        // 30.12.2026 — среда; 31.12 выходной по переносу; 1.01.2027 и 4–8 января нерабочие,
        // 2–3 и 9–10 января выходные; первый рабочий день — понедельник 11 января
        assert_eq!(cal.add_workdays(day("2026-12-30"), 1), day("2027-01-11"));
        assert_eq!(cal.add_workdays(day("2026-12-31"), 1), day("2027-01-11"));
        assert_eq!(cal.add_workdays(day("2027-01-01"), 1), day("2027-01-11"));
        assert_eq!(cal.add_workdays(day("2027-01-08"), 1), day("2027-01-11"));
        // срок УК: запрос 29.12.2026, три рабочих дня — 30.12, 11.01, 12.01
        assert_eq!(cal.add_workdays(day("2026-12-29"), 3), day("2027-01-12"));
        // 2026: 9 января — перенесённый выходной, первый рабочий день после каникул — понедельник 12 января
        assert_eq!(cal.add_workdays(day("2026-01-08"), 1), day("2026-01-12"));
        for d in [
            "2026-12-31",
            "2026-01-01",
            "2026-01-09",
            "2027-01-04",
            "2027-01-08",
        ] {
            assert!(!cal.is_workday(day(d)), "{d}");
        }
        assert!(cal.is_workday(day("2026-01-12")) && cal.is_workday(day("2027-01-11")));
    }

    /// Перенос по постановлению № 1187: суббота 20.02.2027 рабочая, понедельник 22.02 выходной.
    #[test]
    fn transferred_days_off_and_working_saturday() {
        let cal = real();
        assert!(cal.is_workday(day("2027-02-20")), "рабочая суббота");
        assert!(!cal.is_workday(day("2027-02-22")), "перенесённый выходной");
        assert!(!cal.is_workday(day("2027-02-23")), "праздник");
        assert!(
            !cal.is_workday(day("2027-02-21")),
            "воскресенье рядом с рабочей субботой"
        );
        // пятница 19.02 + 1 рабочий день — рабочая суббота, а не понедельник
        assert_eq!(cal.add_workdays(day("2027-02-19"), 1), day("2027-02-20"));
        // дальше воскресенье, понедельник и вторник нерабочие: второй рабочий день — среда 24 февраля
        assert_eq!(cal.add_workdays(day("2027-02-19"), 2), day("2027-02-24"));
        // 2 января (суббота) перенесено на пятницу 5 ноября, 3 января — на 31 декабря 2027 года
        assert!(!cal.is_workday(day("2027-11-05")) && !cal.is_workday(day("2027-12-31")));
        assert_eq!(cal.add_workdays(day("2027-11-03"), 1), day("2027-11-08"));
        assert_eq!(cal.add_workdays(day("2027-12-30"), 1), day("2028-01-03"));
    }

    /// Праздник на выходной переносится на ближайший понедельник (статья 112 ТК РФ).
    #[test]
    fn holiday_on_weekend_moves_to_monday() {
        let cal = real();
        // 8 марта 2026 — воскресенье, выходной в понедельник 9 марта
        assert_eq!(cal.add_workdays(day("2026-03-06"), 1), day("2026-03-10"));
        // 9 мая 2026 — суббота, выходной 11 мая; 1 мая — пятница
        assert_eq!(cal.add_workdays(day("2026-05-08"), 1), day("2026-05-12"));
        assert_eq!(cal.add_workdays(day("2026-04-30"), 1), day("2026-05-04"));
        // 2027: 1 мая — суббота, 3 мая выходной; 9 мая — воскресенье, 10 мая выходной; 12 июня — суббота, 14 июня выходной
        assert_eq!(cal.add_workdays(day("2027-04-30"), 1), day("2027-05-04"));
        assert_eq!(cal.add_workdays(day("2027-05-07"), 1), day("2027-05-11"));
        assert_eq!(cal.add_workdays(day("2027-06-11"), 1), day("2027-06-15"));
        // 4 ноября 2026 — среда
        assert_eq!(cal.add_workdays(day("2026-11-03"), 1), day("2026-11-05"));
    }

    /// Число рабочих дней по месяцам сходится с производственным календарём КонсультантПлюс,
    /// цифры которого записаны в самом файле (поле `check`).
    #[test]
    fn month_totals_match_the_published_calendar() {
        #[derive(Deserialize)]
        struct Check {
            workdays: u32,
            workdays_by_month: Vec<u32>,
        }
        #[derive(Deserialize)]
        struct CheckedYear {
            check: Check,
        }
        #[derive(Deserialize)]
        struct CheckedFile {
            years: std::collections::BTreeMap<String, CheckedYear>,
        }
        let path = Calendar::default_path().expect("файл найден");
        let file: CheckedFile =
            serde_json::from_str(&std::fs::read_to_string(path).expect("читается"))
                .expect("разобран");
        let cal = real();
        assert_eq!(file.years.len(), 2, "в файле 2026 и 2027");
        for (key, year) in &file.years {
            let y: i32 = key.parse().expect("год");
            assert!(cal.knows_year(y));
            let months: Vec<u32> = (1..=12).map(|m| cal.workdays_in_month(y, m)).collect();
            assert_eq!(
                months, year.check.workdays_by_month,
                "{y}: рабочих дней по месяцам"
            );
            assert_eq!(
                months.iter().sum::<u32>(),
                year.check.workdays,
                "{y}: всего"
            );
            assert_eq!(year.check.workdays, 247);
        }
    }

    #[test]
    fn unknown_years_are_weekends_only() {
        let cal = real();
        assert!(!cal.knows_year(2028) && cal.knows_year(2027));
        // 1 января 2028 — суббота, но 3 января (понедельник) календарь 2028 года не знает: рабочий день
        assert!(cal.is_workday(day("2028-01-03")));
        assert!(cal.is_workday(day("2028-02-23")));
    }

    #[test]
    fn broken_files_are_rejected() {
        let year = |body: &str| format!(r#"{{"years": {{"2026": {{{body}}}}}}}"#);
        let bad = [
            // суббота среди будней
            year(r#""days_off": [{"date": "2026-01-03"}]"#),
            // дата не из своего года
            year(r#""days_off": [{"date": "2027-01-05"}]"#),
            // будний день среди рабочих суббот
            year(r#""working_weekends": [{"date": "2026-01-05"}]"#),
            // дважды
            year(r#""days_off": [{"date": "2026-01-05"}, {"date": "2026-01-05"}]"#),
            r#"{"years": {"две тысячи": {}}}"#.to_string(),
            r#"{"years": 1}"#.to_string(),
        ];
        for json in bad {
            assert!(Calendar::from_json(&json).is_err(), "{json}");
        }
        let ok = Calendar::from_json(&year(
            r#""days_off": [{"date": "2026-01-05", "name": "x", "moved_from": "2026-01-03"}], "working_weekends": [{"date": "2026-01-03"}]"#,
        ))
        .expect("годится");
        assert!(!ok.is_workday(day("2026-01-05")) && ok.is_workday(day("2026-01-03")));
    }
}
