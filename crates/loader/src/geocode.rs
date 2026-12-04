//! Координаты домов, куда назначены выезды (`scripts/geocode_houses.py`).
//!
//! Откуда координаты: если задан `YANDEX_GEOCODER_KEY` (в окружении или в `.env`) — геокодер Яндекса,
//! иначе Nominatim (OpenStreetMap): не чаще одного запроса в секунду, запросы по очереди.
//! В запрос уходит только адрес дома.
//!
//! Найденное пишется в `houses.lat` и `houses.lon` и дописывается в `data/derived/house_coords.csv`.
//! Кэш читается из двух файлов: `data/reference/house_coords.csv` (если он есть) и `data/derived/house_coords.csv`.
//! При каждом запуске и после каждой загрузки кэш применяется к базе, поэтому после пересоздания базы
//! координаты возвращаются без запросов. Дома, которые не нашлись, запоминаются
//! в `data/derived/house_coords_missing.csv`, чтобы не спрашивать о них при каждом запуске.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use inspector_domain::address::{
    norm_house, norm_street, split_appeal_address, split_registry_address,
};
use inspector_domain::route::km;
use postgres::Client;
use regex::Regex;
use serde_json::Value;

use crate::files::{Table, field};
use crate::py::float_repr;
use crate::pycompat::{PyRegex, collapse_ws, lower_e, rx, split_ws, strip, translate};
use crate::settings::Settings;

pub struct Args {
    /// Добавить дома всех открытых обращений.
    pub all_open: bool,
    /// Заново спросить о домах, которые раньше не нашлись.
    pub retry: bool,
}

const CACHE_REFERENCE: &str = "data/reference/house_coords.csv";
const CACHE: &str = "data/derived/house_coords.csv";
const MISSING: &str = "data/derived/house_coords_missing.csv";
const CACHE_FIELDS: [&str; 5] = ["municipality", "address", "lat", "lon", "source"];
const MISSING_FIELDS: [&str; 4] = ["municipality", "address", "source", "reason"];

// Калининградская область: всё, что вне этих границ, — ошибка геокодера
const LAT_MIN: f64 = 54.2;
const LAT_MAX: f64 = 55.4;
const LON_MIN: f64 = 19.5;
const LON_MAX: f64 = 23.0;
const REGION: &str = "Калининградская область";
const USER_AGENT: &str = "inspector-prototype/0.1";
const NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org/search";
/// Пауза между запросами: правила Nominatim — не чаще одного в секунду.
const NOMINATIM_PAUSE: Duration = Duration::from_millis(1100);
const YANDEX_URL: &str = "https://geocode-maps.yandex.ru/v1/";
const YANDEX_PAUSE: Duration = Duration::from_millis(200);
/// Ответы дальше друг от друга — это разные дома с одинаковым адресом.
const SAME_PLACE_KM: f64 = 0.3;

const VISIT_HOUSES: &str = "
    select house_id from prescriptions where status in ('действует', 'срок истёк, проверка не проведена')
    union
    select a.house_id from appeal_state s join appeals a on a.id = s.appeal_id where s.knm_date is not null";
const OPEN_HOUSES: &str = "select house_id from appeals where is_open";

const STREET_WORDS: [(&str, &str); 10] = [
    ("ул", "улица"),
    ("пр-кт|пр-т|просп", "проспект"),
    ("пер", "переулок"),
    ("б-р", "бульвар"),
    ("пл", "площадь"),
    ("наб", "набережная"),
    ("ш", "шоссе"),
    ("пр-д", "проезд"),
    ("туп", "тупик"),
    ("мкр", "микрорайон"),
];

/// Почему на запрос нет ответа.
#[derive(Debug)]
enum AskError {
    /// Сервис отказал (нет доступа или превышен лимит): дальше не спрашиваем.
    Refused(String),
    /// Запрос не прошёл (сеть, сбой сервиса): дом не считается ненайденным.
    Failed(String),
}

type Point = (f64, f64);
/// Точка либо причина, по которой дом не найден.
type Answer = Result<Point, String>;

/// Шаблон без `\b`, написанный как в Python: нужен там, где от вхождения берётся больше, чем умеет `PyRegex`.
fn plain_rx(pattern: &str) -> Regex {
    Regex::new(&translate(pattern).source).unwrap_or_else(|e| panic!("шаблон {pattern:?}: {e}"))
}

static STREET_ABBR: LazyLock<Vec<(PyRegex, &'static str)>> = LazyLock::new(|| {
    STREET_WORDS
        .iter()
        .map(|(abbr, word)| (rx(&format!(r"(?i)^(?:{abbr})\.?\s+(.+)$")), *word))
        .collect()
});
static INITIAL: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\b[А-ЯЁ]\.\s*"));

/// «ул. Ю.Гагарина» -> «улица Гагарина»: сокращения раскрываем, инициалы убираем.
fn full_street(street: &str) -> String {
    let s = strip(street);
    let s = STREET_ABBR
        .iter()
        .find_map(|(abbr, word)| abbr.groups(s).map(|[name]| format!("{word} {name}")))
        .unwrap_or_else(|| s.to_string());
    strip(&collapse_ws(&INITIAL.sub(&s, ""))).to_string()
}

// «дом» раньше «д»: иначе от «Дом 12» остаётся «ом 12»
static HOUSE_WORD: LazyLock<PyRegex> = LazyLock::new(|| rx(r"(?i)^\s*(?:дом|д)\.?\s*"));
// в Python здесь просмотр вперёд `(?=\d)`; цифра после корпуса в шаблон начала следующего вхождения
// не входит, поэтому её можно забрать в группу и вернуть при замене
static KORPUS: LazyLock<Regex> =
    LazyLock::new(|| plain_rx(r"(?i)[,\s]+(?:корпус|корп|к)\.?\s*(\d)"));
static STROENIE: LazyLock<Regex> =
    LazyLock::new(|| plain_rx(r"(?i)[,\s]+(?:строение|стр)\.?\s*(\d)"));

/// «д. 5А, корп. 1» -> «5А к1».
fn house_number(house: &str) -> String {
    let h = HOUSE_WORD.sub(strip(house), "");
    let h = KORPUS.replace_all(&h, " к${1}");
    let h = STROENIE.replace_all(&h, " с${1}");
    strip(&h).to_string()
}

static SETTLEMENT_KIND: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"(?i)^(?:г|город|п|пос|поселок|посёлок|с|село|д|дер|пгт|х|ст)\.?\s+"));

/// «г. Гурьевск» -> «Гурьевск», «п. Храброво» -> «Храброво».
fn settlement_name(part: &str) -> String {
    SETTLEMENT_KIND.sub(strip(part), "").into_owned()
}

/// Дом из базы, о котором спрашиваем.
struct HouseRec {
    id: i64,
    municipality: String,
    territory: String,
    address: String,
    registry_address: String,
    has_coords: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Query {
    place: String,
    area: String,
    street: String,
    house: String,
}

static RANGE_START: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(\d+[А-Яа-яЁё]?)\s*[-–]\s*\d"));

/// Варианты запроса по дому, от более надёжного к менее надёжному.
///
/// Адрес из реестра содержит населённый пункт, но номер дома там бывает диапазоном («д. 24-26»),
/// поэтому вторым вариантом идёт тот же населённый пункт с номером дома из обращений.
fn queries(house: &HouseRec) -> Vec<Query> {
    let (street, number) = split_appeal_address(&house.address);
    let (street, number) = (full_street(&street), house_number(&number));
    let asked = !street.is_empty() && !number.is_empty();
    let mut out = Vec::new();
    if !house.registry_address.is_empty() {
        let (_, settlement, reg_street, reg_house) =
            split_registry_address(&house.registry_address);
        let place = settlement_name(&settlement);
        if !place.is_empty() && !reg_house.is_empty() {
            out.push(Query {
                place: place.clone(),
                area: String::new(),
                street: full_street(&reg_street),
                house: house_number(&reg_house),
            });
            if asked {
                out.push(Query {
                    place,
                    area: String::new(),
                    street: street.clone(),
                    house: number.clone(),
                });
            }
        }
    }
    if out.is_empty() && asked && !house.territory.is_empty() {
        let (place, area) = if house.territory.contains("Город Калининград") {
            ("Калининград".to_string(), String::new())
        } else {
            // известен только округ: улица с таким названием может быть в нескольких посёлках
            (String::new(), house.territory.clone())
        };
        out.push(Query {
            place,
            area,
            street,
            house: number,
        });
    }
    // дом «27-29» на карте бывает записан двумя домами, 27 и 29: последним вариантом спрашиваем первый номер
    for q in out.clone() {
        if let Some([first]) = RANGE_START.groups(&q.house) {
            out.push(Query {
                house: first.to_string(),
                ..q
            });
        }
    }
    let mut seen = Vec::new();
    out.retain(|q| {
        let key = (
            q.place.clone(),
            q.area.clone(),
            lower_e(&q.street),
            q.house.to_lowercase(),
        );
        let new = !seen.contains(&key);
        if new {
            seen.push(key);
        }
        new
    });
    out
}

fn query_text(q: &Query) -> String {
    [REGION, &q.area, &q.place, &q.street, &q.house]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn in_region((lat, lon): Point) -> bool {
    (LAT_MIN..=LAT_MAX).contains(&lat) && (LON_MIN..=LON_MAX).contains(&lon)
}

/// Тот ли дом вернул геокодер: «24» подходит к «24-26», «4А» не подходит к «4».
fn same_house(asked: &str, got: &str) -> bool {
    let (Some(a), Some(b)) = (norm_house(asked), norm_house(got)) else {
        return false;
    };
    if a.first == a.last && b.first == b.last {
        return a == b;
    }
    if a.first > b.last || b.first > a.last {
        return false;
    }
    // в диапазоне «29-37» только нечётные номера
    [(&a, &b), (&b, &a)].into_iter().all(|(single, range)| {
        !(single.first == single.last
            && range.first % 2 == range.last % 2
            && single.first % 2 != range.first % 2)
    })
}

/// Все слова есть в тексте отдельными словами, а не кусками других слов.
fn has_words(words: &str, text: &str) -> bool {
    let text = lower_e(text);
    let inside_word =
        |c: Option<char>| c.is_some_and(|c| matches!(c, 'а'..='я' | 'a'..='z' | '0'..='9'));
    split_ws(&lower_e(words)).all(|word| {
        // по одному символу, а не `match_indices`: тот пропускает вхождения, которые перекрываются с предыдущим
        text.char_indices().any(|(at, _)| {
            text[at..].starts_with(word)
                && !inside_word(text[..at].chars().next_back())
                && !inside_word(text[at + word.len()..].chars().next())
        })
    })
}

/// «улица Разина» и «улица Степана Разина» — одна улица: слова одного названия целиком входят в другое.
fn same_street(asked: &str, road: &str, full_name: &str) -> bool {
    let words = |s: &str| {
        split_ws(&norm_street(s))
            .map(str::to_string)
            .collect::<BTreeSet<_>>()
    };
    let a = words(asked);
    if a.is_empty() {
        return false;
    }
    if road.is_empty() {
        // у дома на карте улица не указана: ищем название в полном адресе
        return has_words(&a.into_iter().collect::<Vec<_>>().join(" "), full_name);
    }
    let b = words(road);
    !b.is_empty() && (a.is_subset(&b) || b.is_subset(&a))
}

struct Geocoder {
    agent: ureq::Agent,
    /// Ключ геокодера Яндекса; без него спрашиваем Nominatim.
    key: Option<String>,
}

impl Geocoder {
    fn new(key: Option<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            .build()
            .new_agent();
        Geocoder { agent, key }
    }

    fn source(&self) -> &'static str {
        if self.key.is_some() {
            "yandex"
        } else {
            "nominatim"
        }
    }

    fn pause(&self) -> Duration {
        if self.key.is_some() {
            YANDEX_PAUSE
        } else {
            NOMINATIM_PAUSE
        }
    }

    fn ask(&self, q: &Query) -> Result<Answer, AskError> {
        match &self.key {
            Some(key) => self.ask_yandex(q, key),
            None => self.ask_nominatim(q),
        }
    }

    fn http_json(&self, url: &str, params: &[(&str, &str)]) -> Result<Value, AskError> {
        // в тексте ошибки может оказаться адрес запроса, а в нём ключ: наружу его не показываем
        let hide_key = |text: String| match &self.key {
            Some(key) => text.replace(key.as_str(), "***"),
            None => text,
        };
        let mut response = self
            .agent
            .get(url)
            .query_pairs(params.iter().copied())
            .call()
            .map_err(|e| AskError::Failed(hide_key(e.to_string())))?;
        let status = response.status().as_u16();
        if matches!(status, 401 | 403 | 429) {
            return Err(AskError::Refused(format!("сервис ответил {status}")));
        }
        if !(200..300).contains(&status) {
            return Err(AskError::Failed(format!("сервис ответил {status}")));
        }
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| AskError::Failed(hide_key(e.to_string())))?;
        serde_json::from_str(&body).map_err(|e| AskError::Failed(e.to_string()))
    }

    fn ask_nominatim(&self, q: &Query) -> Result<Answer, AskError> {
        let viewbox = format!("{LON_MIN:?},{LAT_MAX:?},{LON_MAX:?},{LAT_MIN:?}");
        let mut params = vec![
            ("format", "jsonv2"),
            ("countrycodes", "ru"),
            ("addressdetails", "1"),
            ("limit", "5"),
            ("accept-language", "ru"),
            ("viewbox", viewbox.as_str()),
            ("bounded", "1"),
        ];
        let text = if q.place.is_empty() {
            format!("{} {}, {}", q.street, q.house, q.area)
        } else {
            format!("{} {}", q.house, q.street)
        };
        if q.place.is_empty() {
            params.push(("q", &text));
        } else {
            params.extend([("street", text.as_str()), ("city", q.place.as_str())]);
        }
        let place = if q.place.is_empty() {
            split_ws(&q.area).next().unwrap_or("")
        } else {
            &q.place
        };
        let unclear = || AskError::Failed("непонятный ответ Nominatim".into());
        let data = self.http_json(NOMINATIM_URL, &params)?;
        let (mut good, mut outside): (Vec<Point>, bool) = (Vec::new(), false);
        for r in data.as_array().ok_or_else(unclear)? {
            let text =
                |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
            let name = text(r, "display_name");
            let address = r.get("address").unwrap_or(&Value::Null);
            if !(same_house(&q.house, &text(address, "house_number"))
                && same_street(&q.street, &text(address, "road"), &name)
                && has_words(place, &name))
            {
                continue;
            }
            let number = |key: &str| match r.get(key) {
                Some(Value::String(s)) => strip(s).parse::<f64>().ok(),
                Some(v) => v.as_f64(),
                None => None,
            };
            let point = (
                number("lat").ok_or_else(unclear)?,
                number("lon").ok_or_else(unclear)?,
            );
            if in_region(point) {
                good.push(point);
            } else {
                outside = true;
            }
        }
        let Some(&first) = good.first() else {
            let reason = if outside {
                "точка вне Калининградской области"
            } else {
                "такого дома нет на карте OpenStreetMap"
            };
            return Ok(Err(reason.into()));
        };
        if good[1..].iter().any(|&g| km(first, g) > SAME_PLACE_KM) {
            return Ok(Err(
                "нашлось несколько домов с таким адресом в разных местах".into(),
            ));
        }
        Ok(Ok(first))
    }

    /// Подходит только точный ответ «дом».
    fn ask_yandex(&self, q: &Query, key: &str) -> Result<Answer, AskError> {
        let text = query_text(q);
        let params = [
            ("apikey", key),
            ("geocode", text.as_str()),
            ("format", "json"),
            ("lang", "ru_RU"),
            ("results", "1"),
        ];
        let unclear = || AskError::Failed("непонятный ответ геокодера Яндекса".into());
        let data = self.http_json(YANDEX_URL, &params)?;
        let members = data
            .pointer("/response/GeoObjectCollection/featureMember")
            .and_then(Value::as_array)
            .ok_or_else(unclear)?;
        for m in members {
            let object = m.get("GeoObject").unwrap_or(&Value::Null);
            let info = object
                .pointer("/metaDataProperty/GeocoderMetaData")
                .unwrap_or(&Value::Null);
            let is = |key: &str, want: &str| info.get(key).and_then(Value::as_str) == Some(want);
            if !is("kind", "house") || !is("precision", "exact") {
                continue;
            }
            // у Яндекса сначала долгота
            let pos = object
                .pointer("/Point/pos")
                .and_then(Value::as_str)
                .ok_or_else(unclear)?;
            let mut numbers = split_ws(pos).map(|n| n.parse::<f64>().ok());
            let (Some(Some(lon)), Some(Some(lat)), None) =
                (numbers.next(), numbers.next(), numbers.next())
            else {
                return Err(unclear());
            };
            return Ok(if in_region((lat, lon)) {
                Ok((lat, lon))
            } else {
                Err("точка вне Калининградской области".into())
            });
        }
        Ok(Err("Яндекс не нашёл точно такой дом".into()))
    }
}

/// Файлы с найденными координатами в порядке применения: справочный, затем накопленный.
fn cache_files(settings: &Settings) -> [PathBuf; 2] {
    [settings.path(CACHE_REFERENCE), settings.path(CACHE)]
}

/// Переносит координаты из файлов-кэшей в базу. Возвращает, сколько домов обновлено.
pub fn apply_cache(client: &mut Client, settings: &Settings) -> Result<u64> {
    let mut tx = client.transaction()?;
    let update = tx.prepare(
        "update houses set lat = $1, lon = $2 where municipality = $3 and (address = $4 or $4 = any(aliases))
            and (lat is distinct from $1 or lon is distinct from $2)",
    )?;
    let mut updated = 0;
    for path in cache_files(settings) {
        let Some(table) = Table::read_if_exists(&path)? else {
            continue;
        };
        let cols = ["municipality", "address", "lat", "lon"].map(|name| table.col(name));
        let [Some(municipality), Some(address), Some(lat), Some(lon)] = cols else {
            continue;
        };
        for row in &table.rows {
            let number = |col| strip(field(row, col)).parse::<f64>();
            let (Ok(lat), Ok(lon)) = (number(lat), number(lon)) else {
                continue;
            };
            updated += tx.execute(
                &update,
                &[&lat, &lon, &field(row, municipality), &field(row, address)],
            )?;
        }
    }
    tx.commit()?;
    Ok(updated)
}

/// Дописывает строку сразу: если запуск прервётся, найденное не пропадёт.
fn append_cache(path: &Path, row: [&str; 5]) -> Result<()> {
    let wrap = || format!("не удалось записать {}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(wrap)?;
    }
    let new = !path.exists();
    let file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .with_context(wrap)?;
    let mut out = csv_writer(file);
    if new {
        out.write_record(CACHE_FIELDS).with_context(wrap)?;
    }
    out.write_record(row).with_context(wrap)?;
    out.flush().with_context(wrap)
}

/// Строки заканчиваются `\r\n`, как их пишет модуль csv в Python: файлы у двух программ общие.
fn csv_writer(file: std::fs::File) -> csv::Writer<std::fs::File> {
    csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(file)
}

/// Дом, который геокодер не нашёл: строка файла `house_coords_missing.csv`.
struct Missing {
    municipality: String,
    address: String,
    source: String,
    reason: String,
}

fn read_missing(path: &Path) -> Result<Vec<Missing>> {
    let Some(table) = Table::read_if_exists(path)? else {
        return Ok(Vec::new());
    };
    let [municipality, address, source, reason] = table.cols(MISSING_FIELDS)?;
    // как словарь в Python: при повторе дома остаётся место первой строки и значения последней
    let mut out: Vec<Missing> = Vec::new();
    for row in &table.rows {
        let get = |col| field(row, col).to_string();
        let item = Missing {
            municipality: get(municipality),
            address: get(address),
            source: get(source),
            reason: get(reason),
        };
        match out
            .iter_mut()
            .find(|m| m.municipality == item.municipality && m.address == item.address)
        {
            Some(known) => *known = item,
            None => out.push(item),
        }
    }
    Ok(out)
}

fn write_missing(path: &Path, rows: &[Missing]) -> Result<()> {
    let wrap = || format!("не удалось записать {}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(wrap)?;
    }
    let mut out = csv_writer(std::fs::File::create(path).with_context(wrap)?);
    out.write_record(MISSING_FIELDS).with_context(wrap)?;
    for m in rows {
        out.write_record([&m.municipality, &m.address, &m.source, &m.reason])
            .with_context(wrap)?;
    }
    out.flush().with_context(wrap)
}

/// Адрес для отчёта: с населённым пунктом, если он известен.
fn label(house: &HouseRec) -> String {
    let place = match queries(house).first() {
        Some(q) if !q.place.is_empty() => q.place.clone(),
        Some(q) => q.area.clone(),
        None => house.territory.clone(),
    };
    if place.is_empty() {
        house.address.clone()
    } else {
        format!("{place}, {}", house.address)
    }
}

/// `round(x, 6)` из Python: до шести знаков по точному двоичному значению.
fn round6(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap_or(x)
}

/// Итог обхода домов без координат.
#[derive(Default)]
struct Outcome {
    found: usize,
    not_found: Vec<(usize, String)>,
    failed: Vec<(usize, String)>,
}

pub fn run(settings: &Settings, args: &Args) -> Result<()> {
    let geocoder = Geocoder::new(settings.get("YANDEX_GEOCODER_KEY"));
    let source = geocoder.source();
    let (mut client, database) = settings.connect()?;
    println!("база: {database}");

    let restored = apply_cache(&mut client, settings)?;
    let wanted = if args.all_open {
        format!("{VISIT_HOUSES} union {OPEN_HOUSES}")
    } else {
        VISIT_HOUSES.to_string()
    };
    let houses: Vec<HouseRec> = client
        .query(
            &format!(
                "select id, municipality, territory, address, registry_address, lat, lon from houses
                 where id in ({wanted}) order by territory, address"
            ),
            &[],
        )?
        .iter()
        .map(|row| {
            let text = |col: &str| row.get::<_, Option<String>>(col).unwrap_or_default();
            HouseRec {
                id: row.get("id"),
                municipality: text("municipality"),
                territory: text("territory"),
                address: text("address"),
                registry_address: text("registry_address"),
                has_coords: row.get::<_, Option<f64>>("lat").is_some()
                    && row.get::<_, Option<f64>>("lon").is_some(),
            }
        })
        .collect();
    let todo: Vec<&HouseRec> = houses.iter().filter(|h| !h.has_coords).collect();
    println!(
        "Домов нужно: {}. Из кэша восстановлено: {restored}. Без координат: {}. Источник: {source}.",
        houses.len(),
        todo.len()
    );

    // о ком уже спрашивали у этого же источника и не нашли
    let missing_path = settings.path(MISSING);
    let mut missing = read_missing(&missing_path)?;
    let walked = walk(&mut client, settings, &geocoder, args, &todo, &mut missing);
    // список ненайденных сохраняется и тогда, когда обход прервался ошибкой
    if !missing.is_empty() || missing_path.exists() {
        write_missing(&missing_path, &missing)?;
    }
    let outcome = walked?;

    let had = houses.len() - todo.len();
    println!("\nДомов нужно было: {}", houses.len());
    println!(
        "Координаты есть: {} (найдено сейчас: {}, было в базе и кэше: {had})",
        had + outcome.found,
        outcome.found
    );
    println!("Не найдено: {}", outcome.not_found.len());
    for (i, reason) in &outcome.not_found {
        println!("  {} — {reason}", label(todo[*i]));
    }
    if !outcome.failed.is_empty() {
        println!(
            "Не удалось спросить: {} (запустите команду ещё раз)",
            outcome.failed.len()
        );
        for (i, reason) in &outcome.failed {
            println!("  {} — {reason}", label(todo[*i]));
        }
    }
    Ok(())
}

/// Спрашивает геокодер о домах без координат по очереди, с паузой между запросами.
fn walk(
    client: &mut Client,
    settings: &Settings,
    geocoder: &Geocoder,
    args: &Args,
    todo: &[&HouseRec],
    missing: &mut Vec<Missing>,
) -> Result<Outcome> {
    let source = geocoder.source();
    let cache = settings.path(CACHE);
    let mut out = Outcome::default();
    let (mut last, mut errors, mut refused): (Option<Instant>, u32, Option<String>) =
        (None, 0, None);
    for (i, h) in todo.iter().enumerate() {
        let known = missing
            .iter()
            .position(|m| m.municipality == h.municipality && m.address == h.address);
        if let Some(known) = known.map(|k| &missing[k])
            && known.source == source
            && !args.retry
        {
            out.not_found
                .push((i, format!("{} (проверено раньше)", known.reason)));
            continue;
        }
        let variants = queries(h);
        if variants.is_empty() {
            out.not_found
                .push((i, "неизвестен населённый пункт".into()));
            continue;
        }
        if let Some(refused) = &refused {
            out.failed.push((i, refused.clone()));
            continue;
        }
        let mut answer: Result<Answer, AskError> = Ok(Err(String::new()));
        for q in &variants {
            if let Some(wait) =
                last.and_then(|at| (at + geocoder.pause()).checked_duration_since(Instant::now()))
            {
                sleep(wait);
            }
            answer = geocoder.ask(q);
            last = Some(Instant::now());
            if !matches!(answer, Ok(Err(_))) {
                break;
            }
        }
        let answer = match answer {
            Ok(answer) => {
                errors = 0;
                answer
            }
            Err(AskError::Refused(why)) => {
                let why = format!("запросы остановлены: {why}");
                out.failed.push((i, why.clone()));
                refused = Some(why);
                continue;
            }
            Err(AskError::Failed(why)) => {
                errors += 1;
                out.failed.push((i, format!("запрос не прошёл: {why}")));
                if errors >= 3 {
                    refused = Some("запросы остановлены: три сбоя подряд".into());
                }
                continue;
            }
        };
        let shown = match answer {
            Ok((lat, lon)) => {
                let (lat, lon) = (round6(lat), round6(lon));
                client.execute(
                    "update houses set lat = $1, lon = $2 where id = $3",
                    &[&lat, &lon, &h.id],
                )?;
                append_cache(
                    &cache,
                    [
                        &h.municipality,
                        &h.address,
                        &float_repr(lat),
                        &float_repr(lon),
                        source,
                    ],
                )?;
                if let Some(known) = known {
                    missing.remove(known);
                }
                out.found += 1;
                "найден".to_string()
            }
            Err(reason) => {
                let item = Missing {
                    municipality: h.municipality.clone(),
                    address: h.address.clone(),
                    source: source.to_string(),
                    reason: reason.clone(),
                };
                match known {
                    Some(known) => missing[known] = item,
                    None => missing.push(item),
                }
                out.not_found.push((i, reason.clone()));
                reason
            }
        };
        println!("  {}/{} {}: {shown}", i + 1, todo.len(), label(h));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {

    #[test]
    fn house_word_is_removed_whole() {
        assert_eq!(super::house_number("Дом 12"), "12");
        assert_eq!(super::house_number("д. 5А, корп. 1"), "5А к1");
        assert_eq!(super::house_number("дом 7"), "7");
    }

    use super::*;

    fn house(territory: &str, address: &str, registry_address: &str) -> HouseRec {
        HouseRec {
            id: 1,
            municipality: "27701000".into(),
            territory: territory.into(),
            address: address.into(),
            registry_address: registry_address.into(),
            has_coords: false,
        }
    }

    fn q(place: &str, area: &str, street: &str, house: &str) -> Query {
        Query {
            place: place.into(),
            area: area.into(),
            street: street.into(),
            house: house.into(),
        }
    }

    /// Ответы посчитаны функциями из `scripts/geocode_houses.py`.
    #[test]
    fn address_parts_like_python() {
        let streets = [
            ("ул. Ю.Гагарина", "улица Гагарина"),
            ("Пр-кт. Советский", "проспект Советский"),
            ("пр-кт Мира", "проспект Мира"),
            ("  б-р  Л. Шевцовой ", "бульвар Шевцовой"),
            ("Гайдара", "Гайдара"),
            ("ул.Гайдара", "ул.Гайдара"),
            ("наб. Адмирала Трибуца", "набережная Адмирала Трибуца"),
        ];
        for (street, full) in streets {
            assert_eq!(full_street(street), full, "{street}");
        }
        let numbers = [
            ("д. 5А, корп. 1", "5А к1"),
            ("5А к1", "5А к1"),
            // так в Python: из «д|дом» шаблон берёт первое, «д»
            ("Дом 12, строение 3", "12 с3"),
            ("24-26", "24-26"),
            ("7, к. 2, стр. 1", "7 к2 с1"),
            ("10 К", "10 К"),
        ];
        for (house, number) in numbers {
            assert_eq!(house_number(house), number, "{house}");
        }
        let places = [
            ("г. Гурьевск", "Гурьевск"),
            ("п. Храброво", "Храброво"),
            ("пгт Янтарный", "Янтарный"),
            ("", ""),
        ];
        for (part, name) in places {
            assert_eq!(settlement_name(part), name, "{part}");
        }
    }

    /// Ответы посчитаны функцией `queries` из `scripts/geocode_houses.py`.
    #[test]
    fn queries_like_python() {
        let kaliningrad = "Городской округ \"Город Калининград\"";
        let with_registry = house(
            kaliningrad,
            "ул. А.Невского, д. 143",
            "236008, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143",
        );
        assert_eq!(
            queries(&with_registry),
            [
                q("Калининград", "", "улица Невского", "137-143"),
                q("Калининград", "", "улица Невского", "143"),
                q("Калининград", "", "улица Невского", "137"),
            ]
        );
        assert_eq!(label(&with_registry), "Калининград, ул. А.Невского, д. 143");
        let city_only = house(kaliningrad, "ул. Гайдара, д. 90", "");
        assert_eq!(
            queries(&city_only),
            [q("Калининград", "", "улица Гайдара", "90")]
        );
        let district = house("Гурьевский муниципальный округ", "ул. Ленина, д. 27-29", "");
        assert_eq!(
            queries(&district),
            [
                q(
                    "",
                    "Гурьевский муниципальный округ",
                    "улица Ленина",
                    "27-29"
                ),
                q("", "Гурьевский муниципальный округ", "улица Ленина", "27"),
            ]
        );
        assert_eq!(
            label(&district),
            "Гурьевский муниципальный округ, ул. Ленина, д. 27-29"
        );
        assert_eq!(queries(&house("", "ул. Ленина, д. 5", "")), []);
        assert_eq!(
            query_text(&q("Калининград", "", "улица Гайдара", "90")),
            "Калининградская область, Калининград, улица Гайдара, 90"
        );
    }

    /// Ответы посчитаны функциями из `scripts/geocode_houses.py`.
    #[test]
    fn answers_are_checked_like_python() {
        assert!(same_house("24", "24-26") && same_house("24-26", "26") && same_house("5А", "5а"));
        assert!(
            !same_house("4А", "4")
                && !same_house("30", "29-37")
                && !same_house("24", "")
                && !same_house("3", "5")
        );
        assert!(has_words(
            "Гурьевск",
            "5, улица Ленина, Гурьевск, Гурьевский округ"
        ));
        assert!(!has_words("Гурьевск", "улица Ленина, Гурьевский округ"));
        assert!(
            has_words("ёлочная аа", "ааа аа Елочная")
                && !has_words("аа", "ааа")
                && has_words("", "x")
        );
        assert!(same_street("улица Разина", "улица Степана Разина", ""));
        assert!(same_street(
            "улица Невского",
            "",
            "137, улица Александра Невского, Калининград"
        ));
        assert!(
            !same_street("улица Невского", "Невская улица", "")
                && !same_street("улица", "улица Ленина", "")
        );
        assert_eq!(round6(54.6464745), 54.646474);
        assert_eq!(round6(20.49158649), 20.491586);
        assert_eq!(round6(54.7283355), 54.728336);
        assert_eq!(round6(2.5e-6), 3e-6);
        assert_eq!(float_repr(round6(20.5000001)), "20.5");
    }
}
