//! Запросы к серверу. Все идут на `/api` того же адреса, с которого открыт сайт.
use gloo_net::http::{Request, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt;

/// Ошибка запроса: код ответа (0 — сервер недоступен) и текст, который можно показать человеку.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<gloo_net::Error> for ApiError {
    fn from(e: gloo_net::Error) -> Self {
        let message = match e {
            gloo_net::Error::SerdeError(e) => format!("Ответ сервера не разобран: {e}"),
            _ => "Сервер не отвечает. Проверьте, что он запущен, и повторите.".to_string(),
        };
        ApiError { status: 0, message }
    }
}

/// Текст ошибки из тела ответа: сервер кладёт его в `detail` строкой или списком непринятых полей.
fn detail(status: u16, body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    match parsed.as_ref().and_then(|v| v.get("detail")) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(items)) if !items.is_empty() => {
            let parts: Vec<String> = items
                .iter()
                .map(|d| {
                    let field = d["loc"].as_array().map(|l| l.iter().skip(1).filter_map(|x| x.as_str()).collect::<Vec<_>>().join(".")).unwrap_or_default();
                    format!("{} — {}", field, d["msg"].as_str().unwrap_or(""))
                })
                .collect();
            format!("Сервер не принял данные: {}", parts.join("; "))
        }
        _ => format!("Ошибка сервера: {status}"),
    }
}

async fn handle<T: DeserializeOwned>(res: Result<Response, gloo_net::Error>) -> Result<T, ApiError> {
    let res = res?;
    if !res.ok() {
        let status = res.status();
        if status == 401 && !res.url().contains("/api/auth/") {
            let _ = leptos::prelude::window().location().replace("/login");
        }
        let body = res.text().await.unwrap_or_default();
        return Err(ApiError { status, message: detail(status, &body) });
    }
    Ok(res.json::<T>().await?)
}

/// Строка запроса из структуры с параметрами: пустые (`None`) поля пропускаются.
pub fn query_string<Q: Serialize>(query: &Q) -> String {
    let value = serde_json::to_value(query).unwrap_or(serde_json::Value::Null);
    let mut parts = Vec::new();
    if let serde_json::Value::Object(map) = value {
        for (k, v) in map {
            let text = match v {
                serde_json::Value::Null => continue,
                serde_json::Value::String(s) if s.is_empty() => continue,
                serde_json::Value::String(s) => s,
                other => other.to_string(),
            };
            parts.push(format!("{}={}", k, String::from(js_sys::encode_uri_component(&text))));
        }
    }
    if parts.is_empty() { String::new() } else { format!("?{}", parts.join("&")) }
}

/// `get("/api/meta")`
pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    handle(Request::get(path).send().await).await
}

/// `get_with("/api/queue", &QueueFilters { assignee: Some(1), ..Default::default() })`
pub async fn get_with<T: DeserializeOwned, Q: Serialize>(path: &str, query: &Q) -> Result<T, ApiError> {
    get(&format!("{path}{}", query_string(query))).await
}

/// `post("/api/appeals/45040/events", &body)`
pub async fn post<T: DeserializeOwned, B: Serialize>(path: &str, body: &B) -> Result<T, ApiError> {
    let req = Request::post(path).json(body)?;
    handle(req.send().await).await
}

/// Отправка файла как есть: `post_bytes("/api/import?filename=new.csv", bytes)`.
pub async fn post_bytes<T: DeserializeOwned>(path: &str, bytes: &[u8]) -> Result<T, ApiError> {
    let req = Request::post(path).header("Content-Type", "application/octet-stream").body(js_sys::Uint8Array::from(bytes))?;
    handle(req.send().await).await
}
