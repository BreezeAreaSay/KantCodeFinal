//! `GET /api/search`: поиск сразу по обращениям, домам и управляющим компаниям.

use axum::Json;
use axum::extract::State;
use inspector_domain::text::{strip, words};
use inspector_dto::{SearchAppeal, SearchResponse};
use tokio_postgres::types::ToSql;

use crate::app::AppState;
use crate::companies::companies_like;
use crate::db;
use crate::error::ApiResult;
use crate::houses::houses_like;
use crate::params::Query;

pub async fn search(State(app): State<AppState>, q: Query) -> ApiResult<Json<SearchResponse>> {
    let query = strip(q.text("q").unwrap_or(""));
    if query.chars().count() < 2 {
        return Ok(Json(SearchResponse::default()));
    }
    let db = app.pool.get().await?;
    let patterns: Vec<String> = words(&query.replace(',', " "))
        .map(|w| format!("%{w}%"))
        .collect();
    let found = if query.bytes().all(|b| b.is_ascii_digit()) {
        // номер целиком и номера, которые с него начинаются: точное совпадение — самое короткое, оно и встанет первым
        db::rows(
            &db,
            "select id, address, problem_code, subsubject, is_open, received from appeals where id::text like $1 order by id limit 6",
            &[&format!("{query}%")],
        )
        .await?
    } else if !patterns.is_empty() {
        let condition = (1..=patterns.len())
            .map(|n| format!("a.address ilike ${n}"))
            .collect::<Vec<_>>()
            .join(" and ");
        let params: Vec<&(dyn ToSql + Sync)> = patterns.iter().map(|p| p as _).collect();
        db::rows(
            &db,
            &format!(
                "select a.id, a.address, a.problem_code, a.subsubject, a.is_open, a.received
                   from appeal_state s join appeals a on a.id = s.appeal_id
                   where a.is_open and {condition}
                   order by s.score desc, a.received, a.id limit 6"
            ),
            &params,
        )
        .await?
    } else {
        Vec::new()
    };
    let appeals = found
        .iter()
        .map(|r| {
            let code: Option<&str> = r.try_get("problem_code")?;
            Ok(SearchAppeal {
                id: r.try_get("id")?,
                address: r.try_get("address")?,
                problem_label: app.problem_label(code, r.try_get("subsubject")?),
                is_open: r.try_get("is_open")?,
                received: r.try_get("received")?,
            })
        })
        .collect::<ApiResult<_>>()?;
    Ok(Json(SearchResponse {
        appeals,
        houses: houses_like(&db, query, 6).await?,
        companies: companies_like(&db, query, 6).await?,
    }))
}
