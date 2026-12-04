//! Образцы ответов работающего сервера: каждый разбирается в свой тип и пишется обратно тем же JSON.
//!
//! Образцы снимает `tools/api-samples/fetch.py` в `data/derived/api-samples/` (папка не в git: в ответах
//! тексты обращений). Если папки нет, тест молча проходит. Другую папку можно указать в `API_SAMPLES_DIR`.
//!
//! Прежний сервер не знает полей второй версии, а в типах они обязательны. Поэтому перед разбором
//! образец дополняется: в каждый объект, где такого ключа нет, ставится значение по умолчанию
//! (см. [`fill_missing`]). Ключи, которые в образце есть, не трогаются: когда сервер начнёт отдавать
//! новые поля, сравниваться будут уже настоящие значения.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use inspector_dto::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn samples_dir() -> PathBuf {
    match std::env::var_os("API_SAMPLES_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/derived/api-samples"),
    }
}

/// Ставит `key` в объект, если его там нет. Возвращает, сколько ключей добавлено.
fn fill(object: &mut Value, key: &str, default: Value) -> usize {
    match object.as_object_mut() {
        Some(map) if !map.contains_key(key) => {
            map.insert(key.to_owned(), default);
            1
        }
        _ => 0,
    }
}

fn each(list: Option<&mut Value>, mut f: impl FnMut(&mut Value) -> usize) -> usize {
    list.and_then(Value::as_array_mut).map_or(0, |items| items.iter_mut().map(&mut f).sum())
}

fn fill_counts(counts: Option<&mut Value>) -> usize {
    counts.map_or(0, |c| fill(c, "uk_waiting", json!(0)))
}

fn fill_queue_item(item: &mut Value) -> usize {
    fill(item, "brief", json!({"kind": "reason", "text": ""})) + fill(item, "chain", json!("нет"))
}

/// Дополняет образец прежнего сервера обязательными полями второй версии. Возвращает, сколько ключей добавлено.
fn fill_missing(folder: &str, sample: &mut Value) -> usize {
    match folder {
        "meta" => fill_counts(sample.get_mut("counts")),
        "queue" => fill_counts(sample.get_mut("counts")) + each(sample.get_mut("items"), fill_queue_item),
        "appeals" => fill(sample, "related_open", json!([])) + fill(sample, "next_step", Value::Null),
        "houses" => each(sample.get_mut("open_appeals"), fill_queue_item),
        "visits" => {
            fill(sample, "start_default", json!(false))
                + fill(sample, "round_trip", json!(true))
                + each(sample.get_mut("points"), |p| fill(p, "priority", json!(3)))
        }
        "load" => each(sample.get_mut("inspectors"), |row| {
            fill(row, "knm", json!(0)) + fill(row, "districts", json!([])) + fill(row, "prescriptions", json!(0)) + fill(row, "knm_7d", json!(0))
        }),
        _ => 0,
    }
}

#[derive(Default)]
struct Tally {
    samples: usize,
    filled: usize,
    problems: Vec<String>,
}

fn check<T: DeserializeOwned + Serialize>(folder: &str, file: &Path, tally: &mut Tally) {
    let name = format!("{folder}/{}", file.file_name().unwrap().to_string_lossy());
    let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut sample: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: не JSON: {e}"));
    tally.samples += 1;
    tally.filled += fill_missing(folder, &mut sample);
    match support::roundtrip::<T>(&sample) {
        Ok((_, diffs)) => tally.problems.extend(diffs.into_iter().take(5).map(|d| format!("{name}: {d}"))),
        Err(e) => tally.problems.push(format!("{name}: {e}")),
    }
}

#[test]
fn samples_roundtrip() {
    let dir = samples_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return; // образцов нет: проверять нечего
    };
    let mut folders: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();

    let mut report: BTreeMap<String, Tally> = BTreeMap::new();
    for folder_path in folders {
        let folder = folder_path.file_name().unwrap().to_string_lossy().into_owned();
        let mut files: Vec<PathBuf> = fs::read_dir(&folder_path)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        let tally = report.entry(folder.clone()).or_default();
        for file in &files {
            match folder.as_str() {
                "meta" => check::<Meta>(&folder, file, tally),
                "queue" => check::<QueueResponse>(&folder, file, tally),
                "appeals" => check::<AppealDetail>(&folder, file, tally),
                "houses" => check::<HouseDetail>(&folder, file, tally),
                "houses-search" => check::<Vec<HouseSearchItem>>(&folder, file, tally),
                "houses-hot" => check::<Vec<HotHouseRow>>(&folder, file, tally),
                "companies" => check::<CompanyDetail>(&folder, file, tally),
                "companies-search" => check::<Vec<CompanyBrief>>(&folder, file, tally),
                "deadlines" => check::<DeadlinesResponse>(&folder, file, tally),
                "visits" => check::<VisitsResponse>(&folder, file, tally),
                "load" => check::<LoadResponse>(&folder, file, tally),
                "load-suggest" => check::<LoadSuggestion>(&folder, file, tally),
                "overview" => check::<Overview>(&folder, file, tally),
                "search" => check::<SearchResponse>(&folder, file, tally),
                "errors" => check::<ErrorBody>(&folder, file, tally),
                _ => {
                    tally.problems.push(format!("{folder}: для этой папки образцов в тесте не назначен тип"));
                    break;
                }
            }
        }
    }

    let (mut samples, mut filled, mut problems) = (0, 0, Vec::new());
    println!("Образцы из {}:", dir.display());
    for (folder, tally) in &report {
        println!("  {folder:17} образцов {:3}, дополнено ключей {:4}, расхождений {}", tally.samples, tally.filled, tally.problems.len());
        samples += tally.samples;
        filled += tally.filled;
        problems.extend(tally.problems.iter().cloned());
    }
    println!("  всего образцов {samples}, дополнено ключей второй версии {filled}, расхождений {}", problems.len());
    assert!(problems.is_empty(), "расхождения с образцами ({}):\n  {}", problems.len(), problems.join("\n  "));
}
