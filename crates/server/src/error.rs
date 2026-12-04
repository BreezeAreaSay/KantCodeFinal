//! Ошибки запросов: код ответа и тело `{"detail": "текст"}`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use inspector_dto::ErrorBody;

/// Ошибка запроса. Сбои базы и пула уходят клиенту кодом 500 без подробностей, подробности — в журнал.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub detail: String,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        ApiError {
            status,
            detail: detail.into(),
        }
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, detail)
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, detail)
    }

    /// Параметры или тело запроса не разобраны: у прежнего сервера это тоже 422, но со списком вместо строки.
    pub fn unprocessable(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, detail)
    }

    pub fn too_large(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, detail)
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, detail)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            detail: self.detail,
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<tokio_postgres::Error> for ApiError {
    fn from(e: tokio_postgres::Error) -> Self {
        // сообщение сервера базы (если оно есть) понятнее, чем обёртка клиента
        match e.as_db_error() {
            Some(db) => tracing::error!(code = db.code().code(), "ошибка базы: {}", db.message()),
            None => tracing::error!("ошибка базы: {e}"),
        }
        ApiError::internal("Ошибка базы данных")
    }
}

impl From<deadpool_postgres::PoolError> for ApiError {
    fn from(e: deadpool_postgres::PoolError) -> Self {
        tracing::error!("нет соединения с базой: {e}");
        ApiError::internal("Нет соединения с базой данных")
    }
}
