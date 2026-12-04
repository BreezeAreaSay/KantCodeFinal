//! Управляющие компании: поиск по названию или ИНН и карточка.

use axum::Json;
use axum::extract::{Path, State};
use deadpool_postgres::GenericClient;
use inspector_dto::{
    CompanyBrief, CompanyCases, CompanyDetail, CompanyRating, CompanyStats, CompanyTopHouse,
    PrescriptionStatusCount,
};

use crate::app::AppState;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::houses::month_series;
use crate::params::Query;

/// Организации, в названии которых есть строка поиска или чей ИНН с неё начинается.
pub async fn companies_like(
    db: &impl GenericClient,
    search: &str,
    limit: i64,
) -> ApiResult<Vec<CompanyBrief>> {
    db::rows(
        db,
        "select inn, name, email, territory, houses_count, rating_score from companies where name ilike $1 or inn like $2 order by houses_count desc nulls last, name limit $3",
        &[&format!("%{search}%"), &format!("{search}%"), &limit],
    )
    .await?
    .iter()
    .map(|r| {
        Ok(CompanyBrief {
            inn: r.try_get("inn")?,
            name: r.try_get("name")?,
            email: r.try_get("email")?,
            territory: r.try_get("territory")?,
            houses_count: r.try_get("houses_count")?,
            rating_score: r.try_get("rating_score")?,
        })
    })
    .collect()
}

/// `GET /api/companies`: поиск управляющей компании по названию или ИНН.
pub async fn find_companies(
    State(app): State<AppState>,
    q: Query,
) -> ApiResult<Json<Vec<CompanyBrief>>> {
    let limit = q.int_within("limit", 20, Some(0), Some(50))?;
    let db = app.pool.get().await?;
    Ok(Json(
        companies_like(&db, q.text("search").unwrap_or(""), limit).await?,
    ))
}

/// `GET /api/companies/{inn}`: карточка управляющей компании.
pub async fn get_company(
    State(app): State<AppState>,
    Path(inn): Path<String>,
) -> ApiResult<Json<CompanyDetail>> {
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let Some(c) = db::opt(
        &db,
        "select inn, name, name_full, type, territory, legal_address, phone, email, site, houses_count, rating_score, rating_rank
           from companies where inn = $1",
        &[&inn],
    )
    .await?
    else {
        return Err(ApiError::not_found("Организация не найдена"));
    };
    let st = db::one(
        &db,
        "select count(distinct h.id) filter (where a.received >= $1::date - 365) as houses_with_appeals,
                count(a.id) filter (where a.received >= $2::date - 365) as appeals_365d,
                count(a.id) filter (where a.received >= $3::date - 90) as appeals_90d,
                count(a.id) filter (where a.is_open) as open_now
           from houses h left join appeals a on a.house_id = h.id where h.uk_inn = $4",
        &[&today, &today, &today, &inn],
    )
    .await?;
    // суммы в базе хранятся как numeric: в ответ они идут обычным числом
    let cases = db::one(
        &db,
        "select count(*) n, coalesce(sum(fine), 0)::float8 fines, coalesce(sum(paid), 0)::float8 paid, count(*) filter (where trigger = 'не исполнено предписание') as not_fulfilled from cases where uk_inn = $1",
        &[&inn],
    )
    .await?;
    let prescriptions = db::rows(
        &db,
        "select status, count(*) n from prescriptions where uk_inn = $1 group by 1 order by 2 desc, 1",
        &[&inn],
    )
    .await?;
    let top = db::rows(
        &db,
        "select h.id, h.address, count(*) n, count(distinct a.applicant) applicants from houses h join appeals a on a.house_id = h.id
           where h.uk_inn = $1 and a.received >= $2::date - 365 group by h.id, h.address order by n desc, applicants desc, h.id limit 10",
        &[&inn, &today],
    )
    .await?;
    let monthly = month_series(
        &db,
        today,
        "select date_trunc('month', a.received)::date as m, count(*) n from houses h join appeals a on a.house_id = h.id
           where a.received between $1 and $2 and h.uk_inn = $3 group by 1",
        &inn,
    )
    .await?;
    let rating = match c.try_get::<_, Option<i32>>("rating_score")? {
        Some(score) => Some(CompanyRating {
            score,
            rank: c.try_get("rating_rank")?,
            of: db::one(
                &db,
                "select count(*) n from companies where rating_rank is not null",
                &[],
            )
            .await?
            .try_get("n")?,
            source: "мониторинг Народного фронта и министерства, 30.06.2026".to_string(),
        }),
        None => None,
    };
    Ok(Json(CompanyDetail {
        inn: c.try_get("inn")?,
        name: c.try_get("name")?,
        name_full: c.try_get("name_full")?,
        r#type: c.try_get("type")?,
        territory: c.try_get("territory")?,
        legal_address: c.try_get("legal_address")?,
        phone: c.try_get("phone")?,
        email: c.try_get("email")?,
        site: c.try_get("site")?,
        houses_count: c.try_get("houses_count")?,
        rating,
        stats: CompanyStats {
            houses_with_appeals: st.try_get("houses_with_appeals")?,
            appeals_365d: st.try_get("appeals_365d")?,
            appeals_90d: st.try_get("appeals_90d")?,
            open_now: st.try_get("open_now")?,
        },
        cases: CompanyCases {
            n: cases.try_get("n")?,
            fines: cases.try_get("fines")?,
            paid: cases.try_get("paid")?,
            not_fulfilled: cases.try_get("not_fulfilled")?,
        },
        prescriptions: prescriptions
            .iter()
            .map(|r| {
                Ok(PrescriptionStatusCount {
                    status: r.try_get("status")?,
                    n: r.try_get("n")?,
                })
            })
            .collect::<ApiResult<_>>()?,
        top_houses: top
            .iter()
            .map(|r| {
                Ok(CompanyTopHouse {
                    id: r.try_get("id")?,
                    address: r.try_get("address")?,
                    n: r.try_get("n")?,
                    applicants: r.try_get("applicants")?,
                })
            })
            .collect::<ApiResult<_>>()?,
        monthly,
    }))
}
