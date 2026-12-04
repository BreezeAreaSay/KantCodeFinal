//! Подключение к базе и короткие обёртки над запросами.
//!
//! Запросы идут через подготовленные выражения, которые соединение помнит: текст запроса разбирается базой один раз.
//! Функции принимают и соединение, и транзакцию.

use chrono::NaiveDate;
use deadpool_postgres::{GenericClient, Manager, ManagerConfig, Pool, RecyclingMethod};
use tokio_postgres::types::ToSql;
use tokio_postgres::{NoTls, Row};

use crate::error::{ApiError, ApiResult};

/// Параметры запроса.
pub type Params<'a> = &'a [&'a (dyn ToSql + Sync)];

/// Пул соединений по адресу вида `postgresql://kant@127.0.0.1:54329/inspector`.
pub fn pool(url: &str, size: usize) -> Result<Pool, String> {
    let config: tokio_postgres::Config = url
        .parse()
        .map_err(|e| format!("DATABASE_URL не разобран: {e}"))?;
    let manager = Manager::from_config(
        config,
        NoTls,
        ManagerConfig {
            recycling_method: RecyclingMethod::Fast,
        },
    );
    Pool::builder(manager)
        .max_size(size)
        .build()
        .map_err(|e| format!("пул соединений не создан: {e}"))
}

pub async fn rows(db: &impl GenericClient, sql: &str, params: Params<'_>) -> ApiResult<Vec<Row>> {
    let statement = db.prepare_cached(sql).await?;
    Ok(db.query(&statement, params).await?)
}

/// Первая строка ответа или `None`.
pub async fn opt(db: &impl GenericClient, sql: &str, params: Params<'_>) -> ApiResult<Option<Row>> {
    Ok(rows(db, sql, params).await?.into_iter().next())
}

/// Первая строка ответа; запрос, который её не вернул, — ошибка сервера.
pub async fn one(db: &impl GenericClient, sql: &str, params: Params<'_>) -> ApiResult<Row> {
    opt(db, sql, params)
        .await?
        .ok_or_else(|| ApiError::internal("Запрос к базе не вернул строку"))
}

pub async fn exec(db: &impl GenericClient, sql: &str, params: Params<'_>) -> ApiResult<u64> {
    let statement = db.prepare_cached(sql).await?;
    Ok(db.execute(&statement, params).await?)
}

/// Доводит схему базы, собранной прежней версией, до нынешней: команды повторяемые, на новой базе ничего не меняют.
/// Загрузчик создаёт всё по db/schema.sql; сервер дополняет только то, что появилось после первой загрузки.
pub async fn migrate(db: &impl GenericClient) -> ApiResult<()> {
    exec(
        db,
        "alter table appeal_state add column if not exists inspect_due date",
        &[],
    )
    .await?;
    Ok(())
}

/// «Сегодня» прототипа: всегда из таблицы `meta`, не из часов компьютера.
pub async fn today_of(db: &impl GenericClient) -> ApiResult<NaiveDate> {
    let row = opt(db, "select value from meta where key = 'today'", &[]).await?;
    let value: Option<String> = row.map(|r| r.try_get(0)).transpose()?;
    value
        .and_then(|v| v.trim().parse().ok())
        .ok_or_else(|| ApiError::internal("В таблице meta нет «сегодня»: загрузите данные в базу"))
}
