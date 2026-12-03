//! `POST /api/import`: загрузка обращений файлом. Вторая версия.

use serde::{Deserialize, Serialize};

use crate::queue::QueueItem;

/// Параметры `POST /api/import`. Тело запроса — сам файл (`Content-Type: application/octet-stream`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportQuery {
    /// Имя файла: по расширению сервер понимает формат (`.parquet`, `.csv`, `.xlsx`).
    pub filename: String,
}

/// Ответ `POST /api/import`: что стало со строками файла.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportResponse {
    /// Строк в файле.
    pub rows: i64,
    /// Добавлено обращений.
    pub added: i64,
    /// Из них открыто и встало в очередь.
    pub opened: i64,
    /// Из них сохранено только для истории дома.
    pub history: i64,
    /// Пропущено: такие обращения уже есть в базе.
    pub duplicates: i64,
    /// Пропущено: строки без текста.
    pub no_text: i64,
    /// Сколько добавленных обращений не привязалось к дому из реестра.
    pub no_house: i64,
    /// До пяти строк очереди из добавленных, от большего балла.
    pub top: Vec<QueueItem>,
}
