//! Сверка модулей steps, workload, intake и text с Python на «золотых» наборах.
//! Наборы лежат в `tests/golden-rules/`, их собрала прежняя версия на Python (из проекта удалена).

use std::collections::HashMap;
use std::path::Path;

use chrono::NaiveDate;
use inspector_domain::intake::{
    column_name, csv_delimiter, decode_text, extension, float_cell, house_address, parse_date,
};
use inspector_domain::steps::{
    BriefRow, Related, StepState, brief, next_step, pending_same, uk_short_name,
};
use inspector_domain::text::{short, without_greeting};
use inspector_domain::workload::plan;
use serde_json::{Value, json};

fn date(v: &Value) -> Option<NaiveDate> {
    v.as_str().map(|s| s.parse().expect("дата в наборе"))
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn answer(name: &str, input: &Value) -> Value {
    match name {
        "uk_short_name" => json!(uk_short_name(text(input))),
        "brief" => {
            let row = &input["row"];
            let reasons: Vec<&str> = row["reasons"]
                .as_array()
                .map(|list| list.iter().map(|r| text(&r["text"])).collect())
                .unwrap_or_default();
            let row = BriefRow {
                uk_status: text(&row["uk_status"]),
                uk_due: date(&row["uk_due"]),
                knm_date: date(&row["knm_date"]),
                // в Python пустой номер дома и пустой ИНН считаются отсутствующими
                has_house: row["house_id"].as_i64().is_some_and(|id| id != 0),
                has_uk: !text(&row["uk_inn"]).is_empty(),
                reasons: &reasons,
            };
            let house_pending = input["house_pending"].as_bool().unwrap_or(false);
            json!(brief(&row, date(&input["sent"]), house_pending))
        }
        "next_step" => {
            let state = &input["state"];
            let state = StepState {
                uk_status: text(&state["uk_status"]),
                citizen_status: text(&state["citizen_status"]),
                uk_due: date(&state["uk_due"]),
                knm_date: date(&state["knm_date"]),
            };
            let related: Vec<Related<'_>> = input["related"]
                .as_array()
                .expect("related")
                .iter()
                .map(|o| Related {
                    id: o["id"].as_i64().expect("id"),
                    same_problem: o["same_problem"].as_bool().expect("same_problem"),
                    uk_status: text(&o["uk_status"]),
                })
                .collect();
            let uk_name = input["uk"].as_object().map(|uk| text(&uk["name"]));
            let reply_due = date(&input["reply_due"]).expect("reply_due");
            json!({
                "step": next_step(&state, uk_name, &related, reply_due),
                "pending_same": pending_same(&related),
            })
        }
        "plan" => {
            let pairs = |v: &Value| -> Vec<(i32, Value)> {
                v.as_array()
                    .expect("список пар")
                    .iter()
                    .map(|p| (p[0].as_i64().expect("номер") as i32, p[1].clone()))
                    .collect()
            };
            let open_now: Vec<(i32, i64)> = pairs(&input["open_now"])
                .into_iter()
                .map(|(id, open)| (id, open.as_i64().expect("открытых")))
                .collect();
            let movable: HashMap<i32, Vec<i64>> = pairs(&input["movable"])
                .into_iter()
                .map(|(id, list)| {
                    let ids = list.as_array().expect("обращения");
                    (id, ids.iter().map(|a| a.as_i64().expect("id")).collect())
                })
                .collect();
            let res = plan(&open_now, &movable, |_| &[]);
            let moves: Vec<Value> = res
                .moves
                .iter()
                .map(|m| json!([m.appeal, m.from, m.to]))
                .collect();
            json!({
                "limit": res.limit,
                "moves": moves,
                "from": res.from,
                "after": {"min": res.after_min, "max": res.after_max},
            })
        }
        "short" => json!(short(
            text(&input["text"]),
            input["n"].as_u64().expect("n") as usize
        )),
        "without_greeting" => json!(without_greeting(text(input))),
        "house_address" => json!(house_address(text(input))),
        "parse_date" => json!(parse_date(text(input)).map(|d| d.to_string())),
        "column_name" => json!(column_name(text(input))),
        "extension" => json!(extension(text(input))),
        "float_cell" => json!(float_cell(float_from_bits(text(input)))),
        "csv_delimiter" => json!(char::from(csv_delimiter(text(input))).to_string()),
        "decode_text" => {
            let bytes: Vec<u8> = input
                .as_array()
                .expect("байты")
                .iter()
                .map(|b| b.as_u64().expect("байт") as u8)
                .collect();
            json!(decode_text(&bytes))
        }
        other => panic!("неизвестный набор {other}"),
    }
}

/// Число из его битов, записанных целым: так оно доходит из Python без потерь.
fn float_from_bits(s: &str) -> f64 {
    f64::from_bits(s.parse().expect("биты числа"))
}

#[test]
fn rules_match_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden-rules");
    let names = [
        "uk_short_name",
        "brief",
        "next_step",
        "plan",
        "short",
        "without_greeting",
        "house_address",
        "parse_date",
        "column_name",
        "extension",
        "float_cell",
        "csv_delimiter",
        "decode_text",
    ];
    let mut failures = Vec::new();
    for name in names {
        let path = dir.join(format!("{name}.jsonl"));
        let body =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut cases = 0;
        for line in body.lines() {
            let case: Value = serde_json::from_str(line).expect("строка набора");
            let got = answer(name, &case["in"]);
            if got != case["out"] {
                failures.push(format!(
                    "{name}: вход {}\n  Python: {}\n  Rust:   {got}",
                    case["in"], case["out"]
                ));
            }
            cases += 1;
        }
        assert!(cases >= 10, "{name}: случаев {cases}");
    }
    assert!(
        failures.is_empty(),
        "расхождений {}:\n{}",
        failures.len(),
        failures
            .iter()
            .take(15)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
