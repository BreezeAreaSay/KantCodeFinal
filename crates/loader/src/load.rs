//! Загрузка базы (`scripts/load_db.py`): обращения, дома, организации, дела, демо-предписания.
//!
//! Все таблицы пересоздаются. Сначала всё читается и считается в памяти, потом одной транзакцией пишется
//! в базу: при ошибке в файлах прежняя база остаётся как была. Порядок домов и обращений тот же, что
//! в Python, поэтому их номера (`id`) совпадают. Очередь (`appeal_state`) здесь не считается: её заполняет
//! сервер при запуске.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{Datelike, Days, NaiveDate};
use inspector_domain::ProblemTypes;
use inspector_domain::address::{
    House, house_fits, norm_house, norm_street, short_registry_address, split_appeal_address,
    street_type, territory_of,
};
use postgres::Transaction;
use postgres::binary_copy::BinaryCopyInWriter;
use postgres::types::Type;
use regex::Regex;

use crate::files::{self, Appeal, Table, field, iso_date, non_empty};
use crate::matching::{self, MatchRow, territory_names, territory_word};
use crate::py::value_counts;
use crate::pycompat::{PyRegex, collapse_ws, int, lower_e, rx, split_ws, strip, translate};
use crate::settings::Settings;
use crate::{geocode, sheet};

pub struct Args {
    /// Выгрузка обращений; без неё — `data/raw/appeals.parquet` в корне проекта.
    pub appeals: Option<PathBuf>,
    /// Реестр дел; без него — `data/raw/Жилищный надзор 2026.xlsx` в корне проекта.
    pub registry: Option<PathBuf>,
    /// «Сегодня» прототипа: последний день в датасете.
    pub today: NaiveDate,
    /// Куда дополнительно записать таблицу привязки домов.
    pub keep_matches: Option<PathBuf>,
}

/// Темы, которые ведёт жилищный надзор; остальные обращения нужны только для истории дома.
const MINISTRY_TOPICS: [&str; 6] = [
    "Многоквартирные дома",
    "Содержание многоквартирного дома",
    "Управляющая компания",
    "Теплоснабжение",
    "Горячее водоснабжение",
    "Плата за ЖКУ",
];
const TABLES: &str = "jobs, prescriptions, cases, events, appeal_state, appeals, inspector_districts, inspectors, house_management, houses, companies, meta";
const INSPECTORS: i32 = 20;
const DEFAULT_APPEALS: &str = "data/raw/appeals.parquet";
const DEFAULT_REGISTRY: &str = "data/raw/Жилищный надзор 2026.xlsx";

struct Company {
    inn: String,
    ogrn: Option<String>,
    kind: Option<String>,
    name: String,
    name_full: Option<String>,
    territory: Option<String>,
    legal_address: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    site: Option<String>,
    dispatcher_phone: Option<String>,
    houses_count: Option<i32>,
    rating_score: Option<i32>,
    rating_rank: Option<i32>,
    /// Откуда запись: каталог или рейтинг.
    source: &'static str,
}

/// Запись реестра лицензий: кто и когда управлял домом. Даты — строки `ГГГГ-ММ-ДД` или пусто.
struct License {
    uk_inn: String,
    uk_name: String,
    start: String,
    end: String,
    excluded: String,
    exclusion_basis: String,
}

/// История управления по `houseguid`.
type History = HashMap<String, Vec<License>>;

struct HouseRow {
    id: i64,
    municipality: String,
    territory: String,
    address: String,
    houseguid: Option<String>,
    registry_address: Option<String>,
    aliases: Option<Vec<String>>,
    uk_inn: Option<String>,
    uk_match: String,
    year_built: Option<i32>,
}

struct ManagementRow {
    house_id: i64,
    uk_inn: Option<String>,
    uk_name: String,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    excluded: Option<NaiveDate>,
    exclusion_basis: Option<String>,
}

/// Дома по (первое слово территории, название улицы): номер дома, тип улицы, номер дома в базе.
type StreetIndex = HashMap<(String, String), Vec<(House, &'static str, i64)>>;

struct Houses {
    rows: Vec<HouseRow>,
    management: Vec<ManagementRow>,
    /// Муниципалитет -> написание адреса -> номер дома в базе.
    by_address: HashMap<String, HashMap<String, i64>>,
    by_street: StreetIndex,
}

impl Houses {
    fn id_of(&self, municipality: &str, address: &str) -> Option<i64> {
        self.by_address.get(municipality)?.get(address).copied()
    }
}

struct AppealRow<'a> {
    appeal: &'a Appeal,
    house_id: Option<i64>,
    answer: Option<&'a str>,
    problem_code: String,
    is_open: bool,
    assignee: Option<i32>,
}

struct CaseRow {
    case_date: Option<NaiveDate>,
    article: Option<String>,
    org_name: Option<String>,
    uk_inn: Option<String>,
    house_id: Option<i64>,
    address: Option<String>,
    trigger: &'static str,
    decision: &'static str,
    fine: Option<f64>,
    paid: Option<f64>,
    inspector: Option<i32>,
}

struct PrescriptionRow {
    id: String,
    number: String,
    house_id: Option<i64>,
    uk_inn: Option<String>,
    violation_type: String,
    requirement: String,
    issued: NaiveDate,
    deadline: NaiveDate,
    check: Option<NaiveDate>,
    status: String,
    inspector: i32,
}

pub fn run(settings: &Settings, args: &Args) -> Result<()> {
    let started = Instant::now();
    let today = args.today;
    let types = problem_types(settings)?;
    let schema_path = settings.path("db/schema.sql");
    let schema = std::fs::read_to_string(&schema_path)
        .with_context(|| format!("не удалось прочитать {}", schema_path.display()))?;

    let appeals_path = args
        .appeals
        .clone()
        .unwrap_or_else(|| settings.path(DEFAULT_APPEALS));
    let registry_path = args
        .registry
        .clone()
        .unwrap_or_else(|| settings.path(DEFAULT_REGISTRY));

    let companies = read_companies(settings)?;
    let appeals = files::read_appeals(&appeals_path)?;
    let matches = matching::match_houses(
        &Table::read(&settings.path("data/reference/houses.csv"))?,
        &appeals,
    )?;
    if let Some(path) = &args.keep_matches {
        matching::write_csv(path, &matches)?;
    }
    let history = read_history(settings)?;
    let managed = count_managed_houses(&companies, &history, today);
    let houses = build_houses(settings, &matches, &appeals, &companies, &history, today)?;
    let appeal_rows = build_appeals(&appeals, &houses, &types, today);
    let registry_rows = sheet::read(&registry_path)?;
    let prescriptions = read_prescriptions(settings, &houses)?;

    let (mut client, database) = settings.connect()?;
    println!("база: {database}");
    let mut tx = client.transaction()?;
    tx.batch_execute(&format!("drop table if exists {TABLES} cascade"))?;
    tx.batch_execute(&schema)
        .with_context(|| format!("не удалось создать таблицы по {}", schema_path.display()))?;
    // закрепление за округами: таблица пустая, её заполнит сервер при запуске
    let districts_path = settings.path("db/districts.sql");
    let districts = std::fs::read_to_string(&districts_path)
        .with_context(|| format!("не удалось прочитать {}", districts_path.display()))?;
    tx.batch_execute(&districts)
        .with_context(|| format!("не удалось создать таблицы по {}", districts_path.display()))?;
    tx.execute(
        "insert into meta (key, value) values ('today', $1)",
        &[&today.to_string()],
    )?;
    write_companies(&mut tx, &companies)?;
    // дела считаются здесь, а не заранее: какая из организаций с одинаковым названием достанется делу,
    // зависит от порядка строк в только что заполненной таблице
    let cases = build_cases(&registry_rows, &houses, &org_index(&mut tx)?);
    write_house_counts(&mut tx, &managed)?;
    write_houses(&mut tx, &houses)?;
    write_inspectors(&mut tx)?;
    write_appeals(&mut tx, &appeal_rows)?;
    write_cases(&mut tx, &cases)?;
    write_prescriptions(&mut tx, &prescriptions)?;
    tx.commit()?;
    client.batch_execute("analyze")?;
    let coords = geocode::apply_cache(&mut client, settings)?;

    let open = appeal_rows.iter().filter(|a| a.is_open).count();
    let with_uk = houses.rows.iter().filter(|h| h.uk_inn.is_some()).count();
    println!(
        "обращений {}, открытых {open}, домов {} (с УК {with_uk}), организаций {}",
        appeal_rows.len(),
        houses.rows.len(),
        companies.len()
    );
    println!(
        "дел {}: привязано к дому {}, к организации {}; предписаний {}",
        cases.len(),
        cases.iter().filter(|c| c.house_id.is_some()).count(),
        cases.iter().filter(|c| c.uk_inn.is_some()).count(),
        prescriptions.len()
    );
    println!(
        "{}; координаты из кэша: {coords}",
        matching::summary(&matches)
    );
    println!("очередь не рассчитана: таблица appeal_state пустая, её заполнит сервер при запуске; округа инспекторам он закрепит там же");
    println!("загрузка заняла {:.1} с", started.elapsed().as_secs_f64());
    Ok(())
}

/// Правила типов проблем: путь из `PROBLEM_TYPES`, иначе `config/problem_types.json` в корне проекта.
fn problem_types(settings: &Settings) -> Result<ProblemTypes> {
    let path = settings
        .get("PROBLEM_TYPES")
        .map_or_else(|| settings.path("config/problem_types.json"), PathBuf::from);
    Ok(ProblemTypes::from_path(path)?)
}

fn parse_int(text: &str, what: &str, table: &Table) -> Result<i32> {
    strip(text).parse().map_err(|_| {
        anyhow!(
            "{}: в столбце «{what}» не целое число: «{text}»",
            table.path().display()
        )
    })
}

fn parse_date(text: &str, what: &str, table: &Table) -> Result<NaiveDate> {
    iso_date(text).ok_or_else(|| {
        anyhow!(
            "{}: в столбце «{what}» дата не вида ГГГГ-ММ-ДД: «{text}»",
            table.path().display()
        )
    })
}

fn optional_date(text: &str, what: &str, table: &Table) -> Result<Option<NaiveDate>> {
    non_empty(text)
        .map(|t| parse_date(t, what, table))
        .transpose()
}

/// Организации из каталога, затем те, что есть только в рейтинге. Порядок вставки менять нельзя:
/// от него зависит, как строки лягут в таблицу, а от этого — привязка дел, см. [`org_index`].
fn read_companies(settings: &Settings) -> Result<Vec<Company>> {
    let rating = Table::read(&settings.path("data/reference/uk_rating_2026.csv"))?;
    let [r_inn, r_name, r_score, r_rank] = rating.cols(["inn", "name", "score", "rank"])?;
    // как словарь в Python: порядок ИНН — по первой строке, значения — из последней
    let mut rated: Vec<&str> = Vec::new();
    let mut rating_of: HashMap<&str, &csv::StringRecord> = HashMap::new();
    for row in &rating.rows {
        if rating_of.insert(field(row, r_inn), row).is_none() {
            rated.push(field(row, r_inn));
        }
    }
    let score = |row: &csv::StringRecord| -> Result<(i32, i32)> {
        Ok((
            parse_int(field(row, r_score), "score", &rating)?,
            parse_int(field(row, r_rank), "rank", &rating)?,
        ))
    };

    let catalog = Table::read(&settings.path("data/reference/management_companies.csv"))?;
    let [
        inn,
        ogrn,
        kind,
        name_short,
        name_full,
        territory,
        legal_address,
        phone,
        email,
        site,
        dispatcher,
        count,
    ] = catalog.cols([
        "inn",
        "ogrn",
        "type",
        "name_short",
        "name_full",
        "territory",
        "legal_address",
        "phone",
        "email",
        "site",
        "dispatcher_phone",
        "houses_count",
    ])?;
    let mut out = Vec::with_capacity(catalog.rows.len() + rated.len());
    let mut seen: HashSet<&str> = HashSet::new();
    for row in &catalog.rows {
        let get = |col| field(row, col);
        let optional = |col| non_empty(get(col)).map(str::to_string);
        let rating = rating_of.get(get(inn)).map(|r| score(r)).transpose()?;
        seen.insert(get(inn));
        out.push(Company {
            inn: get(inn).to_string(),
            ogrn: optional(ogrn),
            kind: Some(get(kind).to_string()),
            name: non_empty(get(name_short))
                .unwrap_or(get(name_full))
                .to_string(),
            name_full: Some(get(name_full).to_string()),
            territory: optional(territory),
            legal_address: optional(legal_address),
            phone: optional(phone),
            email: optional(email),
            site: optional(site),
            dispatcher_phone: optional(dispatcher),
            houses_count: Some(match non_empty(get(count)) {
                Some(n) => parse_int(n, "houses_count", &catalog)?,
                None => 0,
            }),
            rating_score: rating.map(|r| r.0),
            rating_rank: rating.map(|r| r.1),
            source: "каталог",
        });
    }
    for inn in rated.into_iter().filter(|inn| !seen.contains(inn)) {
        let row = rating_of[inn];
        let (score, rank) = score(row)?;
        out.push(Company {
            inn: inn.to_string(),
            ogrn: None,
            kind: Some("uk".into()),
            name: field(row, r_name).to_string(),
            name_full: None,
            territory: None,
            legal_address: None,
            phone: None,
            email: None,
            site: None,
            dispatcher_phone: None,
            houses_count: None,
            rating_score: Some(score),
            rating_rank: Some(rank),
            source: "рейтинг",
        });
    }
    Ok(out)
}

/// История управления из реестра лицензий: по ней УК дома определяется на «сегодня» прототипа.
fn read_history(settings: &Settings) -> Result<History> {
    let mut history = History::new();
    let Some(table) = Table::read_if_exists(&settings.path("data/reference/license_registry.csv"))?
    else {
        return Ok(history);
    };
    let [guid, uk_inn, uk_name, start, end, excluded, basis] = table.cols([
        "houseguid",
        "uk_inn",
        "uk_name",
        "start",
        "end",
        "excluded",
        "exclusion_basis",
    ])?;
    for row in &table.rows {
        // в базу даты уйдут датами: лучше споткнуться о плохую запись здесь, чем посреди загрузки
        for (col, what) in [(start, "start"), (end, "end"), (excluded, "excluded")] {
            optional_date(field(row, col), what, &table)?;
        }
        history
            .entry(field(row, guid).to_string())
            .or_default()
            .push(License {
                uk_inn: field(row, uk_inn).to_string(),
                uk_name: field(row, uk_name).to_string(),
                start: field(row, start).to_string(),
                end: field(row, end).to_string(),
                excluded: field(row, excluded).to_string(),
                exclusion_basis: field(row, basis).to_string(),
            });
    }
    Ok(history)
}

/// Кто управляет домом на день `iso` и откуда это известно. `fallback` — УК из справочника домов.
fn uk_today<'a>(
    history: &'a History,
    guid: &str,
    fallback: Option<&'a str>,
    iso: &str,
) -> (Option<&'a str>, &'static str) {
    let Some(records) = history.get(guid).filter(|r| !r.is_empty()) else {
        return (
            fallback,
            if fallback.is_some() {
                "каталог"
            } else {
                ""
            },
        );
    };
    // даты сравниваются строками; из действующих записей берётся с самым поздним началом, из равных — первая
    let mut current: Option<&License> = None;
    for r in records {
        let active = (r.start.is_empty() || r.start.as_str() <= iso)
            && (r.end.is_empty() || r.end.as_str() >= iso)
            && (r.excluded.is_empty() || r.excluded.as_str() > iso);
        if active && current.is_none_or(|best| r.start > best.start) {
            current = Some(r);
        }
    }
    match current {
        Some(r) => (Some(&r.uk_inn), "реестр лицензий"),
        None if fallback.is_some() => (fallback, "каталог"),
        None => (None, "в реестре лицензий действующей записи нет"),
    }
}

/// Сколько домов у каждой организации на «сегодня» прототипа: по всему реестру, а не только по домам из обращений.
/// Считается для организаций, которые есть в реестре лицензий; у остальных остаётся число из каталога.
fn count_managed_houses<'a>(
    companies: &'a [Company],
    history: &History,
    today: NaiveDate,
) -> Vec<(&'a str, i32)> {
    let iso = today.to_string();
    let mut managed: HashMap<&str, i32> = HashMap::new();
    for guid in history.keys() {
        if let (Some(inn), _) = uk_today(history, guid, None, &iso)
            && !inn.is_empty()
        {
            *managed.entry(inn).or_default() += 1;
        }
    }
    let licensees: HashSet<&str> = history
        .values()
        .flatten()
        .map(|r| r.uk_inn.as_str())
        .collect();
    companies
        .iter()
        .map(|c| c.inn.as_str())
        .filter(|inn| licensees.contains(inn))
        .map(|inn| (inn, managed.get(inn).copied().unwrap_or(0)))
        .collect()
}

/// Дома: все адреса с номером дома из обращений.
///
/// Один дом в обращениях пишут по-разному («ул. А.Невского, д. 143», «ул. Александра Невского, д. 137»):
/// всё, что привязалось к одной записи справочника, становится одним домом.
fn build_houses(
    settings: &Settings,
    matches: &[MatchRow],
    appeals: &[Appeal],
    companies: &[Company],
    history: &History,
    today: NaiveDate,
) -> Result<Houses> {
    let iso = today.to_string();
    let known_inn: HashSet<&str> = companies.iter().map(|c| c.inn.as_str()).collect();
    // здесь названия территорий считаются по всем обращениям, а не только с номером дома, как при привязке
    let names = territory_names(appeals);
    // год постройки есть только в старом каталоге; при повторе дома действует последняя строка
    let catalog = Table::read_if_exists(&settings.path("data/reference/houses_catalog.csv"))?;
    let mut year: HashMap<&str, &str> = HashMap::new();
    if let Some(catalog) = &catalog {
        let [guid, built] = catalog.cols(["houseguid", "year_built"])?;
        year.extend(
            catalog
                .rows
                .iter()
                .map(|r| (field(r, guid), field(r, built))),
        );
    }

    let mut groups: Vec<Vec<&MatchRow>> = Vec::new();
    let mut place: HashMap<(&str, String), usize> = HashMap::new();
    for r in matches {
        let key = if r.houseguid.is_empty() {
            format!("адрес:{}", r.address)
        } else {
            r.houseguid.clone()
        };
        let i = *place.entry((&r.municipality, key)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[i].push(r);
    }
    // обе сортировки устойчивые, как в Python: сначала дома из справочника, внутри дома — самое частое написание
    groups.sort_by_key(|rows| rows[0].houseguid.is_empty());

    let mut out = Houses {
        rows: Vec::with_capacity(groups.len()),
        management: Vec::new(),
        by_address: HashMap::new(),
        by_street: StreetIndex::new(),
    };
    let mut used: HashSet<(&str, String)> = HashSet::new();
    for mut rows in groups {
        rows.sort_by_key(|r| Reverse(r.appeals));
        let r = rows[0];
        let (mun, guid) = (r.municipality.as_str(), r.houseguid.as_str());
        let id = out.rows.len() as i64 + 1;

        let mut address = if guid.is_empty() {
            String::new()
        } else {
            short_registry_address(&r.registry_address)
        };
        if address.is_empty() {
            address = r.address.clone();
        }
        if used.contains(&(mun, address.clone())) {
            // адрес из справочника уже занят другим домом: берём свободное написание из обращений
            address = rows
                .iter()
                .find(|x| !used.contains(&(mun, x.address.clone())))
                .map(|x| x.address.clone())
                .unwrap_or_else(|| {
                    format!("{address} ({})", guid.chars().take(8).collect::<String>())
                });
        }
        used.insert((mun, address.clone()));

        let variants: BTreeSet<&str> = rows.iter().map(|x| x.address.as_str()).collect();
        let aliases: Vec<String> = variants
            .iter()
            .filter(|v| **v != address)
            .map(|v| v.to_string())
            .collect();
        let built = year.get(guid).copied().unwrap_or("");
        let year_built = (!built.is_empty() && built.bytes().all(|b| b.is_ascii_digit()))
            .then(|| built.parse::<i32>().ok())
            .flatten()
            .filter(|&y| y > 1700);
        let territory = names.get(mun).copied().unwrap_or("");
        let (inn, source) = if guid.is_empty() {
            (None, "")
        } else {
            uk_today(history, guid, non_empty(&r.uk_inn), &iso)
        };
        let quality = if rows.iter().any(|x| x.quality.starts_with("точное")) {
            "точное"
        } else {
            r.quality.as_str()
        };
        let address_note = if guid.is_empty() {
            String::new()
        } else {
            format!("адрес: {quality}")
        };
        let note: Vec<&str> = [source, address_note.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();

        if !guid.is_empty() {
            for m in history.get(guid).into_iter().flatten() {
                let date = |text: &str| non_empty(text).and_then(iso_date);
                out.management.push(ManagementRow {
                    house_id: id,
                    uk_inn: Some(m.uk_inn.clone()).filter(|inn| known_inn.contains(inn.as_str())),
                    uk_name: m.uk_name.clone(),
                    start: date(&m.start),
                    end: date(&m.end),
                    excluded: date(&m.excluded),
                    exclusion_basis: non_empty(&m.exclusion_basis).map(str::to_string),
                });
            }
        }
        let chosen = (!variants.contains(address.as_str())).then_some(address.as_str());
        for variant in variants.iter().copied().chain(chosen) {
            out.by_address
                .entry(mun.to_string())
                .or_default()
                .insert(variant.to_string(), id);
            let (street, house) = split_appeal_address(variant);
            if let Some(house) = norm_house(&house) {
                let key = (territory_word(territory).to_string(), norm_street(&street));
                out.by_street
                    .entry(key)
                    .or_default()
                    .push((house, street_type(&street), id));
            }
        }
        out.rows.push(HouseRow {
            id,
            municipality: mun.to_string(),
            territory: territory.to_string(),
            houseguid: non_empty(guid).map(str::to_string),
            registry_address: non_empty(&r.registry_address).map(str::to_string),
            aliases: (!aliases.is_empty()).then_some(aliases),
            uk_inn: inn
                .filter(|inn| known_inn.contains(inn))
                .map(str::to_string),
            uk_match: if note.is_empty() {
                "нет".into()
            } else {
                note.join("; ")
            },
            year_built,
            address,
        });
    }
    Ok(out)
}

fn build_appeals<'a>(
    appeals: &'a [Appeal],
    houses: &Houses,
    types: &ProblemTypes,
    today: NaiveDate,
) -> Vec<AppealRow<'a>> {
    // открытыми считаются обращения без ответа с начала осени, а до сентября — за последние 75 дней
    let open_from = if today.month() >= 9 {
        NaiveDate::from_ymd_opt(today.year(), 9, 1).expect("1 сентября есть в любом году")
    } else {
        today - Days::new(75)
    };
    let mut rows = Vec::with_capacity(appeals.len());
    for (i, a) in appeals.iter().enumerate() {
        let number = i as i64 + 1;
        let house_id = houses.id_of(&a.mun, &a.address);
        let answer = strip(&a.answer);
        let is_open = answer.is_empty()
            && a.subject
                .as_deref()
                .is_some_and(|s| MINISTRY_TOPICS.contains(&s))
            && (open_from..=today).contains(&a.received);
        let problem = types.classify(&a.description, a.subsubject.as_deref().unwrap_or(""));
        rows.push(AppealRow {
            appeal: a,
            house_id,
            answer: non_empty(answer),
            problem_code: problem.code,
            is_open,
            // открытые обращения сразу розданы инспекторам: по дому, а без дома — по номеру обращения
            assignee: is_open
                .then(|| (house_id.unwrap_or(number) % i64::from(INSPECTORS)) as i32 + 1),
        });
    }
    rows
}

static ORG_QUOTES: LazyLock<PyRegex> = LazyLock::new(|| rx(r#"[«»"'.,]"#));
static ORG_FORM: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(
        r"\b(?:ооо|ао|оао|зао|муп|общество с ограниченной ответственностью|управляющая компания|управляющая организация|ук)\b",
    )
});

/// Название организации без формы собственности, кавычек и пробелов: по нему дело привязывается к организации.
fn org_key(name: &str) -> String {
    let s = lower_e(name);
    let s = ORG_QUOTES.sub(&s, " ");
    let s = ORG_FORM.sub(&s, " ");
    s.chars()
        .filter(|c| matches!(c, 'а'..='я' | 'a'..='z' | '0'..='9'))
        .collect()
}

static OFFICIAL_PREFIX: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^\s*ДЛ\s+"));
/// Должность (необязательно), фамилия и инициалы: «Иванов И.И.», «Дир. Иванов И. И», «Ген. дир. Петров-Сидоров А.Б.».
static PERSON: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(r"(?:(?:Ген(?:еральный|\.)?\s*)?[Дд]ир(?:ектор|\.)?\s*)?[А-ЯЁ][а-яё]+(?:-[А-ЯЁ][а-яё]+)?\s+[А-ЯЁ]\.\s?[А-ЯЁ]\.?")
});
/// Инициалы перед фамилией: «И.И. Иванов».
static PERSON_INITIALS_FIRST: LazyLock<PyRegex> = LazyLock::new(|| rx(r"[А-ЯЁ]\.\s?[А-ЯЁ]\.\s?[А-ЯЁ][а-яё]+"));
/// Фамилия, имя и отчество полностью.
static PERSON_FULL: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"[А-ЯЁ][а-яё]+\s+[А-ЯЁ][а-яё]+\s+[А-ЯЁ][а-яё]+(?:вич|вна|ична|инична|оглы|кызы)"));

/// «В отношении кого» без пометки «ДЛ» и без людей: в базу попадает только организация.
///
/// В реестре должностное лицо записано по-разному: «ООО … Иванов И.И.», «Иванов И.И. ООО …»,
/// «Дир. Иванов И.И. ООО …», иногда только фамилия. Прежний скрипт на Python убирал фамилию лишь в конце строки,
/// и 45 дел из 700 уходили в базу с фамилией. Здесь человек убирается в любом месте; если кроме него ничего
/// не было, организация считается неуказанной (пустая строка).
fn org_without_person(text: &str) -> String {
    let t = OFFICIAL_PREFIX.sub(strip(text), "");
    let t = PERSON_FULL.sub(&t, " ");
    let t = PERSON.sub(&t, " ");
    let t = PERSON_INITIALS_FIRST.sub(&t, " ");
    strip(&collapse_ws(&t)).to_string()
}

static AMOUNT: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^\s*(\d+(?:\.\d+)?)\s*$"));

/// Сумма из ячейки: только если в ней число и ничего больше.
fn amount(text: &str) -> Option<f64> {
    let [number] = AMOUNT.groups(text)?;
    if number.is_ascii() {
        return number.parse().ok();
    }
    // цифры других письменностей: Python их тоже читает как число
    let ascii: Option<String> = number
        .chars()
        .map(|c| match c {
            '.' => Some('.'),
            _ => int(c.encode_utf8(&mut [0; 4])).and_then(|d| char::from_digit(d as u32, 10)),
        })
        .collect();
    ascii?.parse().ok()
}

/// Первые три заглавные буквы из столбца «Должностное лицо»: по ним инспекторы различаются между собой.
fn initials(text: Option<&str>) -> Option<&str> {
    let text = text?;
    let end = text.char_indices().nth(3).map_or(text.len(), |(i, _)| i);
    let head = &text[..end];
    (head.chars().count() == 3 && head.chars().all(|c| matches!(c, 'А'..='Я' | 'Ё')))
        .then_some(head)
}

static REGION_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?i)калининградск\w+ обл\w*\.?,?|г\.?\s*калининград\w*|калининград\w*";
    Regex::new(&translate(pattern).source).expect("шаблон области и города")
});
static HOUSE_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"\d+\s*[а-яА-Я]?(?:\s*[-–/]\s*\d+\s*[а-яА-Я]?)?";
    Regex::new(&translate(pattern).source).expect("шаблон номера дома")
});

/// Дом дела по адресу из реестра, написанному от руки: улица и номер ищутся среди домов из обращений.
fn find_house(houses: &StreetIndex, text: &str) -> Option<i64> {
    let t = text.replace('\n', " ");
    let territory = Some(territory_of(&[&t]))
        .filter(|s| !s.is_empty())
        .unwrap_or("Городской");
    let t = REGION_WORDS.replace_all(&t, " ");
    let number = HOUSE_NUMBER.find(&t)?;
    let asked = norm_house(number.as_str())?;
    let before = &t[..number.start()];
    let street = norm_street(before);
    let words: Vec<&str> = split_ws(&street).collect();
    let kind = street_type(before);
    // название улицы — последние слова перед номером: от четырёх слов до одного
    for k in (1..=words.len().min(4)).rev() {
        let key = (territory.to_string(), words[words.len() - k..].join(" "));
        let Some(cands) = houses.get(&key) else {
            continue;
        };
        let mut hit: Vec<_> = cands
            .iter()
            .filter(|c| house_fits(Some(&asked), Some(&c.0)).is_some())
            .collect();
        if hit.iter().any(|c| c.1 == kind) {
            hit.retain(|c| c.1 == kind);
        }
        if let Some(found) = hit.iter().find(|c| c.0 == asked).or(hit.first()) {
            return Some(found.2);
        }
    }
    None
}

/// Дела из реестра: должностное лицо заменено номером инспектора, из «в отношении кого» убрана фамилия в конце.
fn build_cases(
    rows: &[sheet::Row],
    houses: &Houses,
    inn_by_name: &HashMap<String, String>,
) -> Vec<CaseRow> {
    // номер инспектора — место по числу дел; дальше двадцатого инспекторов в базе нет
    let who: Vec<Option<&str>> = rows.iter().map(|r| initials(r.get(8))).collect();
    let rank: HashMap<&str, i32> = value_counts(who.iter().copied().flatten())
        .into_iter()
        .zip(1..)
        .map(|((name, _), place)| (name, place))
        .collect();

    let mut out = Vec::with_capacity(rows.len());
    for (r, who) in rows.iter().zip(who) {
        let org = r.get(7).map(org_without_person).filter(|o| !o.is_empty());
        let reason = r.get(3).unwrap_or("").to_lowercase();
        let trigger = if reason.contains("предпис") {
            "не исполнено предписание"
        } else if reason.contains("лп") || reason.contains("фюм") {
            "прочее"
        } else {
            "по обращению"
        };
        let decided = r.get(15).unwrap_or("");
        let fine = amount(decided);
        let decided = decided.to_lowercase();
        let decision = if fine.is_some() {
            "штраф"
        } else if decided.contains("прекращ") || decided.contains("малознач") {
            "прекращено"
        } else if decided.contains("предупрежд") {
            "предупреждение"
        } else if decided.contains("возвра") {
            "возврат"
        } else {
            "решения нет"
        };
        out.push(CaseRow {
            case_date: r.get(5).and_then(sheet::case_date),
            article: r.get(6).map(str::to_string),
            uk_inn: inn_by_name
                .get(&org_key(org.as_deref().unwrap_or("")))
                .cloned(),
            org_name: org,
            house_id: r
                .get(4)
                .and_then(|address| find_house(&houses.by_street, address)),
            address: r.get(4).map(|address| address.replace('\n', " ")),
            trigger,
            decision,
            fine,
            paid: r.get(20).and_then(amount),
            inspector: who
                .and_then(|w| rank.get(w).copied())
                .filter(|&place| place <= INSPECTORS),
        });
    }
    out
}

fn read_prescriptions(settings: &Settings, houses: &Houses) -> Result<Vec<PrescriptionRow>> {
    let table = Table::read(&settings.path("data/demo/prescriptions_demo.csv"))?;
    let [
        id,
        number,
        municipality,
        address,
        uk_inn,
        violation,
        requirement,
        issued,
        deadline,
        check,
        status,
        inspector,
    ] = table.cols([
        "prescription_id",
        "number",
        "municipality",
        "address",
        "uk_inn",
        "violation_type",
        "requirement",
        "issued_date",
        "deadline_date",
        "check_date",
        "status",
        "inspector",
    ])?;
    let mut out = Vec::with_capacity(table.rows.len());
    for row in &table.rows {
        let get = |col| field(row, col);
        // «Инспектор 14» -> 14
        let Some(inspector_number) = split_ws(get(inspector)).next_back() else {
            bail!("{}: пустой столбец «inspector»", table.path().display());
        };
        out.push(PrescriptionRow {
            id: get(id).to_string(),
            number: get(number).to_string(),
            house_id: houses.id_of(get(municipality), get(address)),
            uk_inn: non_empty(get(uk_inn)).map(str::to_string),
            violation_type: get(violation).to_string(),
            requirement: get(requirement).to_string(),
            issued: parse_date(get(issued), "issued_date", &table)?,
            deadline: parse_date(get(deadline), "deadline_date", &table)?,
            check: optional_date(get(check), "check_date", &table)?,
            status: get(status).to_string(),
            inspector: parse_int(inspector_number, "inspector", &table)?,
        });
    }
    Ok(out)
}

fn write_companies(tx: &mut Transaction, companies: &[Company]) -> Result<()> {
    let insert = tx.prepare(
        "insert into companies (inn, ogrn, type, name, name_full, territory, legal_address, phone, email, site,
                                dispatcher_phone, houses_count, rating_score, rating_rank, source)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
    )?;
    for c in companies {
        tx.execute(
            &insert,
            &[
                &c.inn,
                &c.ogrn,
                &c.kind,
                &c.name,
                &c.name_full,
                &c.territory,
                &c.legal_address,
                &c.phone,
                &c.email,
                &c.site,
                &c.dispatcher_phone,
                &c.houses_count,
                &c.rating_score,
                &c.rating_rank,
                &c.source,
            ],
        )
        .with_context(|| format!("организация с ИНН {}", c.inn))?;
    }
    Ok(())
}

/// ИНН организации по названию без формы собственности: так дело из реестра привязывается к организации.
///
/// Названия повторяются: одна и та же организация бывает и в каталоге, и в рейтинге, если ИНН там записан
/// по-разному. Python берёт первую из строк `select ... from companies` без сортировки, а это не порядок
/// вставки: короткие строки рейтинга база кладёт в свободное место ранних страниц. Чтобы дела получили те же
/// организации, таблица читается так же, сразу после вставки и до любых изменений.
fn org_index(tx: &mut Transaction) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for row in tx.query("select inn, name, name_full from companies", &[])? {
        let inn: String = row.get(0);
        let names: [Option<String>; 2] = [row.get(1), row.get(2)];
        for name in names.into_iter().flatten() {
            let key = org_key(&name);
            if !key.is_empty() {
                out.entry(key).or_insert_with(|| inn.clone());
            }
        }
    }
    Ok(out)
}

fn write_house_counts(tx: &mut Transaction, managed: &[(&str, i32)]) -> Result<()> {
    let update = tx.prepare("update companies set houses_count = $1 where inn = $2")?;
    for (inn, count) in managed {
        tx.execute(&update, &[count, inn])?;
    }
    Ok(())
}

/// После вставки с готовыми номерами счётчик таблицы ставится на последний номер, как если бы строки
/// вставлялись по одной.
fn bump_sequence(tx: &mut Transaction, table: &str) -> Result<()> {
    tx.batch_execute(&format!(
        "select setval(pg_get_serial_sequence('{table}', 'id'), (select max(id) from {table}))"
    ))?;
    Ok(())
}

fn write_houses(tx: &mut Transaction, houses: &Houses) -> Result<()> {
    let sink = tx.copy_in(
        "copy houses (id, municipality, territory, address, houseguid, registry_address, aliases, uk_inn,
                      uk_match, year_built) from stdin binary",
    )?;
    let types = [
        Type::INT8,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT_ARRAY,
        Type::TEXT,
        Type::TEXT,
        Type::INT4,
    ];
    let mut writer = BinaryCopyInWriter::new(sink, &types);
    for h in &houses.rows {
        writer.write(&[
            &h.id,
            &h.municipality,
            &h.territory,
            &h.address,
            &h.houseguid,
            &h.registry_address,
            &h.aliases,
            &h.uk_inn,
            &h.uk_match,
            &h.year_built,
        ])?;
    }
    writer.finish()?;
    bump_sequence(tx, "houses")?;

    let sink = tx.copy_in(
        "copy house_management (id, house_id, uk_inn, uk_name, start_date, end_date, excluded_date,
                                exclusion_basis) from stdin binary",
    )?;
    let types = [
        Type::INT8,
        Type::INT8,
        Type::TEXT,
        Type::TEXT,
        Type::DATE,
        Type::DATE,
        Type::DATE,
        Type::TEXT,
    ];
    let mut writer = BinaryCopyInWriter::new(sink, &types);
    for (m, id) in houses.management.iter().zip(1i64..) {
        writer.write(&[
            &id,
            &m.house_id,
            &m.uk_inn,
            &m.uk_name,
            &m.start,
            &m.end,
            &m.excluded,
            &m.exclusion_basis,
        ])?;
    }
    writer.finish()?;
    bump_sequence(tx, "house_management")
}

/// Инспекторы под номерами: настоящих имён в базе нет.
fn write_inspectors(tx: &mut Transaction) -> Result<()> {
    let insert =
        tx.prepare("insert into inspectors (id, name, territory) values ($1, $2, null)")?;
    for i in 1..=INSPECTORS {
        tx.execute(&insert, &[&i, &format!("Инспектор {i}")])?;
    }
    Ok(())
}

fn write_appeals(tx: &mut Transaction, appeals: &[AppealRow]) -> Result<()> {
    let sink = tx.copy_in(
        "copy appeals (id, source, received, subject, subsubject, municipality, house_id, address, applicant,
                       description, answer, problem_code, problem_by, is_open, assignee) from stdin binary",
    )?;
    let types = [
        Type::INT8,
        Type::TEXT,
        Type::DATE,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::INT8,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::TEXT,
        Type::BOOL,
        Type::INT4,
    ];
    let mut writer = BinaryCopyInWriter::new(sink, &types);
    for (row, id) in appeals.iter().zip(1i64..) {
        let a = row.appeal;
        writer
            .write(&[
                &id,
                &"ПОС",
                &a.received,
                &a.subject,
                &a.subsubject,
                &a.mun,
                &row.house_id,
                &non_empty(&a.address),
                &a.applicant,
                &a.description,
                &row.answer,
                &row.problem_code,
                &"правила",
                &row.is_open,
                &row.assignee,
            ])
            .with_context(|| format!("обращение {id}"))?;
    }
    writer.finish()?;
    bump_sequence(tx, "appeals")
}

fn write_cases(tx: &mut Transaction, cases: &[CaseRow]) -> Result<()> {
    // суммы уходят числом с плавающей точкой и становятся numeric уже в базе, как у Python
    let insert = tx.prepare(
        "insert into cases (case_date, article, org_name, uk_inn, house_id, address, trigger, decision, fine, paid,
                            inspector)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9::float8, $10::float8, $11)",
    )?;
    for (c, n) in cases.iter().zip(1..) {
        tx.execute(
            &insert,
            &[
                &c.case_date,
                &c.article,
                &c.org_name,
                &c.uk_inn,
                &c.house_id,
                &c.address,
                &c.trigger,
                &c.decision,
                &c.fine,
                &c.paid,
                &c.inspector,
            ],
        )
        .with_context(|| format!("дело {n} из реестра"))?;
    }
    Ok(())
}

fn write_prescriptions(tx: &mut Transaction, prescriptions: &[PrescriptionRow]) -> Result<()> {
    let insert = tx.prepare(
        "insert into prescriptions (id, number, house_id, uk_inn, violation_type, requirement, issued_date,
                                    deadline_date, check_date, status, inspector, is_demo)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true)",
    )?;
    for p in prescriptions {
        tx.execute(
            &insert,
            &[
                &p.id,
                &p.number,
                &p.house_id,
                &p.uk_inn,
                &p.violation_type,
                &p.requirement,
                &p.issued,
                &p.deadline,
                &p.check,
                &p.status,
                &p.inspector,
            ],
        )
        .with_context(|| format!("предписание {}", p.id))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ответы посчитаны функциями из `scripts/load_db.py`.
    #[test]
    fn org_names_like_python() {
        let keys = [
            ("ООО «УК \"Веста\"»", "веста"),
            (
                "Общество с ограниченной ответственностью \"Управляющая компания Ёлочка-2\"",
                "елочка2",
            ),
            ("МУП ЖКХ г. Светлого", "жкхгсветлого"),
            ("ООО УКБР №5", "укбр5"),
            ("", ""),
        ];
        for (name, key) in keys {
            assert_eq!(org_key(name), key, "{name}");
        }
        let orgs = [
            (
                "ДЛ ООО \"УК Старый Город\" Иванов И.И.",
                "ООО \"УК Старый Город\"",
            ),
            ("  ООО  «Ромашка»\nПетрова А. Б", "ООО «Ромашка»"),
            ("ООО \"Мой дом\"", "ООО \"Мой дом\""),
            ("ДЛ Сидоров П.П.", ""),
            ("Иванов И.И. ООО УК Ромашка", "ООО УК Ромашка"),
            ("Ген. дир. Иванов И.И. ООО Уют", "ООО Уют"),
            ("Дир. Петров-Сидоров А. Б ООО ЖЭУ-23", "ООО ЖЭУ-23"),
            ("Иванов И.И.ООО Мой дом", "ООО Мой дом"),
            ("И.И. Иванов ООО Ромашка", "ООО Ромашка"),
            ("Иванов Иван Иванович ООО Ромашка", "ООО Ромашка"),
            ("ООО ЖЭУ-18", "ООО ЖЭУ-18"),
            ("МУП ЖКХ г. Светлого", "МУП ЖКХ г. Светлого"),
        ];
        for (text, org) in orgs {
            assert_eq!(org_without_person(text), org, "{text}");
        }
    }

    #[test]
    fn amounts_like_python() {
        assert_eq!(amount("25000"), Some(25000.0));
        assert_eq!(amount(" 33923.73\n"), Some(33923.73));
        assert_eq!(amount("١٢.٥"), Some(12.5));
        for not_a_number in [
            "",
            "25 000",
            "1e-05",
            "12.",
            ".5",
            "-5",
            "прекращено",
            "5000 руб.",
        ] {
            assert_eq!(amount(not_a_number), None, "{not_a_number}");
        }
    }

    #[test]
    fn initials_are_three_capital_letters() {
        assert_eq!(initials(Some("ЁЛКин")), Some("ЁЛК"));
        assert_eq!(initials(Some("АБВ")), Some("АБВ"));
        for none in [
            Some("Абв"),
            Some("АБ"),
            Some("ABC"),
            Some(" АБВ"),
            Some(""),
            None,
        ] {
            assert_eq!(initials(none), None, "{none:?}");
        }
    }

    #[test]
    fn manager_on_a_day() {
        let license = |inn: &str, start: &str, end: &str, excluded: &str| License {
            uk_inn: inn.into(),
            uk_name: String::new(),
            start: start.into(),
            end: end.into(),
            excluded: excluded.into(),
            exclusion_basis: String::new(),
        };
        let mut history = History::new();
        history.insert(
            "дом".into(),
            vec![
                license("1", "2015-01-01", "2020-12-31", "2021-01-01"),
                license("2", "2021-01-01", "", ""),
                license("3", "2021-01-01", "", ""),
                license("4", "2027-01-01", "", ""),
            ],
        );
        history.insert(
            "ушёл".into(),
            vec![license("1", "2015-01-01", "", "2026-11-17")],
        );
        let day = "2026-11-17";
        assert_eq!(
            uk_today(&history, "дом", None, day),
            (Some("2"), "реестр лицензий")
        );
        assert_eq!(
            uk_today(&history, "дом", None, "2018-06-01"),
            (Some("1"), "реестр лицензий")
        );
        assert_eq!(
            uk_today(&history, "ушёл", Some("9"), day),
            (Some("9"), "каталог")
        );
        assert_eq!(
            uk_today(&history, "ушёл", None, day),
            (None, "в реестре лицензий действующей записи нет")
        );
        assert_eq!(
            uk_today(&history, "нет такого", Some("9"), day),
            (Some("9"), "каталог")
        );
        assert_eq!(uk_today(&history, "нет такого", None, day), (None, ""));
    }
}
