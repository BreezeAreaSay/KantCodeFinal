//! `POST /api/admin/today`: сменить «сегодня» прототипа и пересчитать очередь.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Тело `POST /api/admin/today`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TodayBody {
    /// Новое «сегодня».
    pub today: NaiveDate,
}

/// Ответ `POST /api/admin/today`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TodayResponse {
    /// Установленное «сегодня».
    pub today: NaiveDate,
    /// Сколько открытых обращений пересчитано.
    pub recomputed: i64,
}
