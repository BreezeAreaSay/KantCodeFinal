//! Сверка с «золотыми» ответами Python (прежняя версия на Python из проекта удалена, ответы лежат в tests/golden).
//!
//! Файл на функцию, строка на случай: `{"in": вход, "out": ответ Python}`. Свой ответ превращается в JSON
//! и сравнивается со строкой `out` байт в байт: так проверяются и значения, и порядок ключей.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use chrono::NaiveDate;
use inspector_domain::address::{
    house_fits, norm_house, norm_street, short_registry_address, split_appeal_address,
    split_registry_address, street_key, street_type, territory_of,
};
use inspector_domain::anonymize::{extract_apartment, leaks, scrub};
use inspector_domain::letters::{add_workdays, citizen_answer, info_letter, uk_request};
use inspector_domain::priority::score;
use inspector_domain::problems::in_season;
use inspector_domain::route::{best_order, km};
use inspector_domain::{CitizenKind, House, Problem, ProblemTypes, ScoreContext, Uk};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::value::RawValue;

pub static TYPES: LazyLock<ProblemTypes> =
    LazyLock::new(|| ProblemTypes::load_default().expect("config/problem_types.json"));

/// Корень рабочей копии: два уровня вверх от папки пакета.
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/domain лежит в рабочей копии")
        .to_path_buf()
}

#[derive(serde::Deserialize)]
struct Case {
    #[serde(rename = "in")]
    input: Value,
    out: Box<RawValue>,
}

fn json<T: Serialize>(value: T) -> String {
    serde_json::to_string(&value).expect("ответ превращается в JSON")
}

fn parse<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone())
        .unwrap_or_else(|e| panic!("вход {value} не разобран: {e}"))
}

/// Строка или `None` из Python: функции переноса вместо `None` принимают пустую строку.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

fn date(value: &Value) -> Option<NaiveDate> {
    value
        .as_str()
        .map(|s| s.parse().unwrap_or_else(|e| panic!("дата {s}: {e}")))
}

fn day(value: &Value) -> NaiveDate {
    date(value).expect("дата обязательна")
}

/// Тип проблемы задан либо целиком («problem»), либо кодом и темой («describe»).
fn problem_of(x: &Value) -> Problem {
    match x.get("problem") {
        Some(problem) => parse(problem),
        None => TYPES.describe(text(&x["describe"][0]), text(&x["describe"][1])),
    }
}

/// Ответ переноса для файла `name` на вход `x`. Тот же список вызовов, по которому собраны ответы.
pub fn answer(name: &str, x: &Value) -> String {
    match name {
        "norm_street" => json(norm_street(text(x))),
        "street_type" => json(street_type(text(x))),
        "street_key" => json(street_key(text(x))),
        "norm_house" => json(norm_house(text(x))),
        "house_fits" => {
            let (asked, known): (Option<House>, Option<House>) = parse(x);
            json(house_fits(asked.as_ref(), known.as_ref()))
        }
        "split_appeal_address" => json(split_appeal_address(text(x))),
        "split_registry_address" => json(split_registry_address(text(x))),
        "short_registry_address" => json(short_registry_address(text(x))),
        "territory_of" => {
            let parts: Vec<&str> = x
                .as_array()
                .expect("список частей")
                .iter()
                .map(text)
                .collect();
            json(territory_of(&parts))
        }
        "classify" => json(TYPES.classify(text(&x[0]), text(&x[1]))),
        "classify_brief" => {
            let p = TYPES.classify(text(&x[0]), text(&x[1]));
            json((p.code, p.label, p.matched_by, p.matched_fragment))
        }
        "describe" => json(TYPES.describe(text(&x[0]), text(&x[1]))),
        "in_season" => {
            let (season, month): (Option<[u32; 2]>, u32) = parse(x);
            json(in_season(season, month))
        }
        "score" => {
            let ctx: ScoreContext = parse(&x["ctx"]);
            json(score(
                &problem_of(x),
                day(&x["appeal_date"]),
                day(&x["today"]),
                &ctx,
                &TYPES,
            ))
        }
        "scrub" => json(scrub(text(x))),
        "leaks" => json(leaks(text(&x[0]), x[1].as_bool().expect("allow_apartment"))),
        "extract_apartment" => json(extract_apartment(text(x))),
        "uk_request" => {
            let uk: Option<Uk> = parse(&x["uk"]);
            let answer_days: i32 = parse(&x["answer_days"]);
            json(uk_request(
                &problem_of(x),
                text(&x["address"]),
                x["apartment"].as_str(),
                uk.as_ref(),
                day(&x["today"]),
                answer_days,
                text(&x["about"]),
            ))
        }
        "info_letter" => {
            let uk: Option<Uk> = parse(&x["uk"]);
            json(info_letter(
                &problem_of(x),
                text(&x["address"]),
                uk.as_ref(),
                text(&x["about"]),
            ))
        }
        "citizen_answer" => match text(&x["kind"]).parse::<CitizenKind>() {
            Ok(kind) => json(citizen_answer(
                kind,
                text(&x["address"]),
                text(&x["uk_name"]),
                date(&x["knm_date"]),
                date(&x["prescription_deadline"]),
            )),
            Err(_) => r#"{"error":"ValueError"}"#.to_string(),
        },
        "add_workdays" => {
            let n: i32 = parse(&x[1]);
            json(add_workdays(day(&x[0]), n))
        }
        "best_order" => {
            let start: (f64, f64) = parse(&x["start"]);
            let pts: Vec<(f64, f64)> = parse(&x["pts"]);
            json(best_order(start, &pts))
        }
        "km_bits" => {
            let (a, b): ((f64, f64), (f64, f64)) = parse(x);
            json(km(a, b).to_bits())
        }
        // сборные проверки большого набора: один вход, несколько функций
        "text_checks" => {
            let t = text(x);
            let clean = scrub(t);
            let after = leaks(&clean.text, false);
            json((
                clean,
                leaks(t, false),
                leaks(t, true),
                extract_apartment(t),
                after,
            ))
        }
        "appeal_address" => {
            let a = text(x);
            let (street, house) = split_appeal_address(a);
            json((
                (&street, &house),
                norm_street(&street),
                street_type(&street),
                street_key(&street),
                norm_house(&house),
                norm_street(a),
                street_type(a),
                norm_house(a),
                extract_apartment(a),
            ))
        }
        "registry_address" => {
            let a = text(x);
            let (area, settlement, street, house) = split_registry_address(a);
            json((
                (&area, &settlement, &street, &house),
                short_registry_address(a),
                territory_of(&[&area, &settlement]),
                territory_of(&[a]),
                norm_street(&street),
                street_type(&street),
                street_key(&street),
                norm_house(&house),
            ))
        }
        "address_noise" => {
            let t = text(x);
            json((
                norm_street(t),
                street_type(t),
                street_key(t),
                norm_house(t),
                split_appeal_address(t),
                split_registry_address(t),
                short_registry_address(t),
                territory_of(&[t]),
            ))
        }
        other => panic!("для файла {other}.jsonl нет разбора"),
    }
}

/// Итог сверки одного файла.
pub struct Tally {
    pub name: String,
    pub cases: usize,
    pub mismatches: usize,
    /// Первые расхождения, для сообщения об ошибке.
    pub examples: Vec<String>,
}

fn clip(s: &str) -> String {
    if s.chars().count() <= 400 {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(400).collect::<String>())
    }
}

/// Место первого различия с небольшим окружением.
fn first_difference(want: &str, got: &str) -> String {
    let same = want
        .chars()
        .zip(got.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let around = |s: &str| {
        s.chars()
            .skip(same.saturating_sub(30))
            .take(90)
            .collect::<String>()
    };
    format!(
        "с символа {same}: Python …{}… / Rust …{}…",
        around(want),
        around(got)
    )
}

fn check_lines(name: &str, first_line: usize, lines: &[&str]) -> (usize, Vec<String>) {
    // после точки в имени — пометка набора: «text_checks.fuzz» сверяется как «text_checks»
    let function = name.split('.').next().unwrap_or(name);
    let mut mismatches = 0;
    let mut examples = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let case: Case = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("{name}.jsonl:{}: {e}", first_line + i));
        let got = answer(function, &case.input);
        if got != case.out.get() {
            mismatches += 1;
            if examples.len() < 5 {
                examples.push(format!(
                    "{name}.jsonl:{}\n  вход:   {}\n  Python: {}\n  Rust:   {}\n  {}",
                    first_line + i,
                    clip(&case.input.to_string()),
                    clip(case.out.get()),
                    clip(&got),
                    first_difference(case.out.get(), &got)
                ));
            }
        }
    }
    (mismatches, examples)
}

/// Сверяет один файл. Большие файлы делятся между потоками.
pub fn check_file(path: &Path) -> Tally {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .expect("имя файла")
        .to_string();
    let content =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines: Vec<&str> = content.lines().filter(|l| !l.is_empty()).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = lines.len().div_ceil(threads).max(500);
    let parts: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = lines
            .chunks(chunk)
            .enumerate()
            .map(|(k, part)| {
                let name = name.as_str();
                scope.spawn(move || check_lines(name, k * chunk + 1, part))
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("поток сверки"))
            .collect()
    });
    let mismatches = parts.iter().map(|(n, _)| n).sum();
    let examples = parts.into_iter().flat_map(|(_, e)| e).take(5).collect();
    Tally {
        name,
        cases: lines.len(),
        mismatches,
        examples,
    }
}

/// Сверяет все `*.jsonl` в папке, по алфавиту.
pub fn check_dir(dir: &Path) -> Vec<Tally> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    files.sort();
    files.iter().map(|path| check_file(path)).collect()
}

/// Печатает итог по файлам и падает, если есть хоть одно расхождение.
pub fn report(set: &str, tallies: &[Tally]) {
    let mut failures = Vec::new();
    for t in tallies {
        println!(
            "{set}: {} — сверено {}, расхождений {}",
            t.name, t.cases, t.mismatches
        );
        failures.extend(t.examples.iter().cloned());
    }
    let (cases, mismatches) = tallies
        .iter()
        .fold((0, 0), |(c, m), t| (c + t.cases, m + t.mismatches));
    println!("{set}: всего сверено {cases}, расхождений {mismatches}");
    assert!(
        mismatches == 0,
        "{set}: расхождений с Python {mismatches} из {cases}\n{}",
        failures.join("\n")
    );
}
