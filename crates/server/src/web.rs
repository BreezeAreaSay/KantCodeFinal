//! Раздача собранного интерфейса и ответы на адреса, которых сервер не знает.
//!
//! Файлы берутся из папки `WEB_DIST`. У интерфейса свои адреса экранов, поэтому любой путь, который не файл
//! и не начинается с `/api/`, отдаёт `index.html`.

use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tower_http::services::{ServeDir, ServeFile};

use crate::app::AppState;
use crate::error::ApiError;

/// Адрес есть, но метод не тот. Прежний сервер на GET отвечал своей общей страницей «нет такого запроса».
pub async fn method_not_allowed(request: Request) -> Response {
    not_served(request.method(), request.uri().path())
}

fn not_served(method: &Method, path: &str) -> Response {
    if matches!(*method, Method::GET | Method::HEAD) && path.starts_with("/api/") {
        ApiError::not_found("Нет такого запроса").into_response()
    } else {
        ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed").into_response()
    }
}

/// Всё, для чего нет своего обработчика: неизвестные запросы `/api/...` и файлы интерфейса.
pub async fn fallback(State(app): State<AppState>, request: Request) -> Response {
    let path = request.uri().path();
    if path.starts_with("/api/") || !matches!(*request.method(), Method::GET | Method::HEAD) {
        return not_served(request.method(), path);
    }
    let dist = app.settings.web_dist();
    let index = dist.join("index.html");
    if !index.is_file() {
        let text = format!(
            "Сервер работает, запросы /api доступны. Интерфейс не собран: в папке {} нет index.html.\n\
             Соберите его командой `trunk build --release` в папке crates/web или укажите готовую папку в переменной WEB_DIST.\n",
            dist.display()
        );
        return ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response();
    }
    let mut files = ServeDir::new(&dist)
        .append_index_html_on_directories(true)
        .fallback(ServeFile::new(index));
    match files.try_call(request).await {
        Ok(response) => response.into_response(),
        Err(e) => {
            tracing::error!("файл интерфейса не прочитан: {e}");
            ApiError::internal("Файл интерфейса не прочитан").into_response()
        }
    }
}
