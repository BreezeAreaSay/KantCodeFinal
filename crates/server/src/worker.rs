//! Обработчик заданий для локальной модели. Отдельная команда: сервер от него не зависит.
//!
//!     inspector worker                 # работает с моделью через Ollama
//!     inspector worker --dry-run       # без модели: проверка самой очереди заданий
//!     inspector worker --once          # обработать накопившиеся задания и выйти
//!
//! Берёт из таблицы `jobs` задания «analyze», спрашивает модель о типе проблемы и сути для письма, записывает
//! результат в обращение и пересчитывает его приоритет. Если модель недоступна или ответила не по схеме,
//! обращение остаётся с типом, который определили правила, а задание помечается ошибкой.

use std::time::Duration;

use deadpool_postgres::GenericClient;
use inspector_domain::ProblemTypes;
use inspector_domain::anonymize::{leaks, scrub};
use inspector_domain::text::strip;
use serde_json::{Value, json};

use crate::app::App;
use crate::db;
use crate::error::ApiError;
use crate::recompute::recompute;

const SYSTEM: &str = "Ты помогаешь инспектору жилищного надзора. По тексту обращения жителя верни JSON:
{\"code\": \"<один из кодов>\", \"about\": \"<суть проблемы одной фразой в родительном падеже, без оценок и эмоций>\", \"apartment_needed\": true|false}
Коды: %s. Если ни один не подходит, верни \"topic\".
Не включай в ответ имена, телефоны, почту и номера документов.
apartment_needed: true, только если проблема находится в конкретной квартире или над ней.
Отвечай только JSON.";

/// Сколько знаков обращения уходит в модель.
const TEXT_LIMIT: usize = 4000;
const MODEL_TIMEOUT: Duration = Duration::from_secs(120);

/// Что пошло не так с одним заданием: текст ложится в `jobs.error`.
type JobError = String;

impl From<ApiError> for JobError {
    fn from(e: ApiError) -> Self {
        e.detail
    }
}

fn system_prompt(types: &ProblemTypes) -> String {
    let codes: Vec<String> = types
        .types()
        .iter()
        .map(|t| format!("{} — {}", t.code, t.label.to_lowercase()))
        .collect();
    SYSTEM.replacen("%s", &codes.join(", "), 1)
}

/// Тело запроса к Ollama: `POST /api/chat`, ответ целиком и строго в JSON.
fn chat_request(model: &str, types: &ProblemTypes, text: &str) -> Value {
    let text: String = text.chars().take(TEXT_LIMIT).collect();
    json!({
        "model": model,
        "stream": false,
        "format": "json",
        "options": {"temperature": 0},
        "messages": [
            {"role": "system", "content": system_prompt(types)},
            {"role": "user", "content": text},
        ],
    })
}

/// Спрашивает модель. Ответ Ollama — `{"message": {"content": "<JSON строкой>"}}`.
fn ask_model(url: &str, request: &Value) -> Result<Value, JobError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(MODEL_TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .post(format!("{}/api/chat", url.trim_end_matches('/')))
        .send_json(request)
        .map_err(|e| format!("модель недоступна: {e}"))?;
    let reply: Value = response
        .body_mut()
        .read_json()
        .map_err(|e| format!("ответ модели не разобран: {e}"))?;
    let content = reply["message"]["content"]
        .as_str()
        .ok_or("в ответе модели нет message.content")?;
    serde_json::from_str(content).map_err(|e| format!("модель ответила не JSON: {e}"))
}

/// Проверяет ответ модели: код типа и суть без персональных данных.
fn checked(res: &Value, types: &ProblemTypes) -> Result<(String, Option<String>), JobError> {
    if !res.is_object() {
        return Err("модель ответила не объектом JSON".to_string());
    }
    let code = match res.get("code") {
        Some(Value::String(code)) if code == "topic" || types.by_code(code).is_some() => {
            code.clone()
        }
        other => {
            let shown = other.map_or_else(|| "None".to_string(), Value::to_string);
            return Err(format!("модель вернула неизвестный код: {shown}"));
        }
    };
    let about = match res.get("about") {
        None | Some(Value::Null) => "",
        Some(Value::String(about)) => strip(about),
        Some(_) => return Err("модель вернула суть не строкой".to_string()),
    };
    // в формулировку попали персональные данные — не используем её
    let clean = !about.is_empty() && leaks(about, false).is_empty();
    Ok((code, clean.then(|| about.to_string())))
}

/// Одно задание: возвращает ответ модели (или правил, если модель не спрашивали) для `jobs.result`.
async fn handle(
    db: &impl GenericClient,
    app: &App,
    appeal_id: Option<i64>,
    dry_run: bool,
) -> Result<Value, JobError> {
    let a = db::opt(
        db,
        "select id, description, subsubject, problem_by from appeals where id = $1",
        &[&appeal_id],
    )
    .await?
    .ok_or("обращения из задания нет в базе")?;
    let read = |e: tokio_postgres::Error| format!("строка обращения не прочитана: {e}");
    let description: String = a.try_get("description").map_err(read)?;
    let subsubject: Option<String> = a.try_get("subsubject").map_err(read)?;
    let problem_by: Option<String> = a.try_get("problem_by").map_err(read)?;
    let id: i64 = a.try_get("id").map_err(read)?;
    // в модель уходит уже очищенный текст
    let clean = scrub(&description).text;
    let res = if dry_run {
        let code = app
            .types
            .classify(&clean, subsubject.as_deref().unwrap_or(""))
            .code;
        json!({"code": code, "about": "", "apartment_needed": false})
    } else {
        let request = chat_request(app.settings.llm_model(), &app.types, &clean);
        let url = app.settings.ollama_url().to_string();
        tokio::task::spawn_blocking(move || ask_model(&url, &request))
            .await
            .map_err(|e| format!("запрос к модели прерван: {e}"))??
    };
    let (code, about) = checked(&res, &app.types)?;
    // решение инспектора модель не перезаписывает
    if problem_by.as_deref() != Some("инспектор") {
        let by = if dry_run {
            "правила"
        } else {
            "модель"
        };
        db::exec(
            db,
            "update appeals set problem_code = $1, problem_by = $2, problem_about = $3 where id = $4",
            &[&code, &by, &about, &id],
        )
        .await?;
        let today = db::today_of(db).await?;
        recompute(db, app, Some(&[id]), today).await?;
    }
    Ok(res)
}

/// Цикл обработчика. `once` — обработать накопившиеся задания и выйти.
pub async fn run(app: &App, dry_run: bool, once: bool) -> Result<(), String> {
    let mut client = app
        .pool
        .get()
        .await
        .map_err(|e| format!("нет соединения с базой: {e}"))?;
    let failed = |e: ApiError| e.detail;
    db::migrate(&client).await.map_err(failed)?;
    loop {
        // задание забирается отдельной командой: второй обработчик его уже не возьмёт
        let job = db::opt(
            &client,
            "update jobs set status = 'в работе', started_at = now()
               where id = (select id from jobs where status = 'новое' order by id for update skip locked limit 1)
               returning id, appeal_id",
            &[],
        )
        .await
        .map_err(failed)?;
        let Some(job) = job else {
            if once {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let job_id: i64 = job.try_get("id").map_err(|e| e.to_string())?;
        let appeal_id: Option<i64> = job.try_get("appeal_id").map_err(|e| e.to_string())?;
        // результат и изменения обращения записываются вместе; при ошибке обращение остаётся как было
        let tx = client.transaction().await.map_err(|e| e.to_string())?;
        let done = match handle(&tx, app, appeal_id, dry_run).await {
            Ok(res) => {
                db::exec(
                    &tx,
                    // clock_timestamp(), а не now(): внутри транзакции now() — её начало, до вызова модели
                    "update jobs set status = 'готово', finished_at = clock_timestamp(), result = $1::jsonb where id = $2",
                    &[&res, &job_id],
                )
                .await
                .map_err(failed)?;
                tx.commit().await.map_err(|e| e.to_string())?;
                None
            }
            Err(why) => {
                tx.rollback().await.map_err(|e| e.to_string())?;
                Some(why)
            }
        };
        if let Some(why) = done {
            let why: String = why.chars().take(500).collect();
            db::exec(
                &client,
                "update jobs set status = 'ошибка', finished_at = now(), error = $1 where id = $2",
                &[&why, &job_id],
            )
            .await
            .map_err(failed)?;
        }
        let appeal = appeal_id.map_or_else(|| "None".to_string(), |id| id.to_string());
        println!("задание {job_id} обращение {appeal}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types() -> ProblemTypes {
        ProblemTypes::load_default().expect("config/problem_types.json")
    }

    #[test]
    fn request_for_ollama() {
        let types = types();
        let request = chat_request("gemma3:4b", &types, &"я".repeat(5000));
        assert_eq!(request["model"], "gemma3:4b");
        assert_eq!(request["stream"], false);
        assert_eq!(request["format"], "json");
        assert_eq!(request["options"]["temperature"], 0);
        assert_eq!(request["messages"][0]["role"], "system");
        assert_eq!(
            request["messages"][1]["content"]
                .as_str()
                .map(|s| s.chars().count()),
            Some(4000)
        );
        let system = request["messages"][0]["content"].as_str().expect("строка");
        let first = &types.types()[0];
        assert!(system.contains(&format!(
            "Коды: {} — {}, ",
            first.code,
            first.label.to_lowercase()
        )));
        assert!(!system.contains("%s") && system.ends_with("Отвечай только JSON."));
    }

    #[test]
    fn model_answers_are_checked() {
        let types = types();
        let known = types.types()[0].code.clone();
        let ok = checked(
            &json!({"code": known, "about": " протечки кровли над квартирой "}),
            &types,
        );
        assert_eq!(
            ok,
            Ok((
                known.clone(),
                Some("протечки кровли над квартирой".to_string())
            ))
        );
        assert_eq!(
            checked(&json!({"code": "topic", "about": null}), &types),
            Ok(("topic".to_string(), None))
        );
        // телефон в формулировке: суть не используется, тип остаётся
        let leaked = checked(
            &json!({"code": known, "about": "жалобы, тел. +7 900 111-22-33"}),
            &types,
        );
        assert_eq!(leaked, Ok((known, None)));
        assert_eq!(
            checked(&json!({"code": "нет такого"}), &types),
            Err("модель вернула неизвестный код: \"нет такого\"".to_string())
        );
        assert!(checked(&json!({"about": "x"}), &types).is_err());
        assert!(checked(&json!(["code"]), &types).is_err());
        assert!(checked(&json!({"code": "topic", "about": 5}), &types).is_err());
    }
}
