//! Общее для тестов: разбор JSON в тип, запись обратно и сравнение с исходным JSON.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Разбирает JSON в `T`, пишет обратно и возвращает расхождения с исходным JSON (пусто — совпало).
///
/// Проверяются оба пути: через текст (так читает интерфейс и пишет сервер) и через `serde_json::Value`.
pub fn roundtrip<T: DeserializeOwned + Serialize>(source: &Value) -> Result<(T, Vec<String>), String> {
    let typed: T = serde_json::from_str(&source.to_string()).map_err(|e| format!("не разобрался из текста: {e}"))?;
    let text = serde_json::to_string(&typed).map_err(|e| format!("не записался: {e}"))?;
    let back: Value = serde_json::from_str(&text).map_err(|e| format!("записанное не читается: {e}"))?;
    let mut diffs = Vec::new();
    diff("$", source, &back, &mut diffs);

    let from_value: T = serde_json::from_value(source.clone()).map_err(|e| format!("не разобрался из Value: {e}"))?;
    let back_value = serde_json::to_value(&from_value).map_err(|e| format!("не записался в Value: {e}"))?;
    if back_value != back {
        diffs.push("$: разбор из текста и из Value дал разный результат".to_owned());
    }
    Ok((typed, diffs))
}

/// Разбирает JSON в `T` и требует, чтобы обратная запись совпала с исходным JSON.
#[allow(dead_code)]
pub fn assert_roundtrip<T: DeserializeOwned + Serialize>(source: Value) -> T {
    match roundtrip::<T>(&source) {
        Ok((typed, diffs)) if diffs.is_empty() => typed,
        Ok((_, diffs)) => panic!("{}: после записи JSON другой:\n  {}", std::any::type_name::<T>(), diffs.join("\n  ")),
        Err(e) => panic!("{}: {e}\n{source:#}", std::any::type_name::<T>()),
    }
}

/// Собирает пути, по которым два JSON расходятся. Значения в сообщениях обрезаны: в образцах есть тексты обращений.
pub fn diff(path: &str, source: &Value, back: &Value, out: &mut Vec<String>) {
    match (source, back) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, va) in a {
                match b.get(key) {
                    Some(vb) => diff(&format!("{path}.{key}"), va, vb, out),
                    None => out.push(format!("{path}.{key}: было {}, после записи ключа нет", short(va))),
                }
            }
            for (key, vb) in b {
                if !a.contains_key(key) {
                    out.push(format!("{path}.{key}: ключа не было, после записи {}", short(vb)));
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{path}: было {} элементов, стало {}", a.len(), b.len()));
            }
            for (i, (va, vb)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), va, vb, out);
            }
        }
        _ if source == back => {}
        _ => out.push(format!("{path}: было {}, стало {}", short(source), short(back))),
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= 60 { text } else { text.chars().take(60).collect::<String>() + "…" }
}
