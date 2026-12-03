//! `POST /api/admin/today`: сменить «сегодня» прототипа и пересчитать очередь.

use axum::Json;
use axum::extract::State;
use inspector_dto::{TodayBody, TodayResponse};

use crate::app::AppState;
use crate::db;
use crate::error::ApiResult;
use crate::params::Body;
use crate::recompute::recompute;

pub async fn set_today(State(app): State<AppState>, body: Body) -> ApiResult<Json<TodayResponse>> {
    let body = TodayBody {
        today: body.date("today")?,
    };
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    db::exec(
        &tx,
        "insert into meta values ('today', $1) on conflict (key) do update set value = excluded.value",
        &[&body.today.to_string()],
    )
    .await?;
    let recomputed = recompute(&tx, &app, None, body.today).await?;
    tx.commit().await?;
    Ok(Json(TodayResponse {
        today: body.today,
        recomputed,
    }))
}
