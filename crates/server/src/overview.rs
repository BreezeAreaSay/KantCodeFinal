//! `GET /api/overview`: «Мой день» — счётчики, первые обращения, сроки, выезды, поступления и горячие дома одним запросом.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use inspector_domain::intake::MINISTRY_TOPICS;
use inspector_dto::{
    HotHouse, Incoming, IncomingDay, Overview, OverviewCounts, OverviewDay, OverviewQuery,
};

use crate::app::{AppState, plus_days};
use crate::db;
use crate::deadlines::deadline_items;
use crate::error::ApiResult;
use crate::houses::hot_houses;
use crate::params::{Query, inspector_id};
use crate::queue::{QUEUE_SQL, queue_counts, queue_rows};
use crate::visits::visits_of;

pub async fn overview(State(app): State<AppState>, q: Query) -> ApiResult<Json<Overview>> {
    let query = OverviewQuery {
        assignee: inspector_id(q.required_int("assignee")?),
    };
    let assignee = query.assignee;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let first_open: Option<NaiveDate> = db::one(
        &db,
        "select min(a.received) as d from appeal_state s join appeals a on a.id = s.appeal_id
           where a.is_open and a.assignee = $1 and s.citizen_status <> 'итоговый ответ'",
        &[&assignee],
    )
    .await?
    .try_get("d")?;
    let take = db::rows(
        &db,
        &format!("{QUEUE_SQL} where a.is_open and a.assignee = $1 order by s.score desc, a.received, a.id limit 5"),
        &[&assignee],
    )
    .await?;
    let deadlines = deadline_items(&db, &app, today, None, Some(assignee)).await?;
    let trips = visits_of(&db, &app, today, Some(assignee), (None, None), true).await?;
    // год назад — тот же день недели, поэтому сдвиг на 364 дня, а не на 365
    let (start, year) = (plus_days(today, -29), 364);
    let mut got: HashMap<NaiveDate, i64> = HashMap::new();
    for r in db::rows(
        &db,
        "select received, count(*) n from appeals where subject = any($1)
           and (received between $2 and $3 or received between $4 and $5) group by 1",
        &[
            &MINISTRY_TOPICS.as_slice(),
            &start,
            &today,
            &plus_days(start, -year),
            &plus_days(today, -year),
        ],
    )
    .await?
    {
        got.insert(r.try_get("received")?, r.try_get("n")?);
    }
    let days: Vec<IncomingDay> = (0..30)
        .map(|i| {
            let day = plus_days(start, i);
            IncomingDay {
                day,
                n: got.get(&day).copied().unwrap_or(0),
                before: got.get(&plus_days(day, -year)).copied().unwrap_or(0),
            }
        })
        .collect();
    let hot = hot_houses(&db, today, 5)
        .await?
        .into_iter()
        .map(|h| HotHouse {
            house_id: h.house_id,
            address: h.address,
            uk_name: h.uk_name,
            appeals_90d: h.appeals_90d,
            applicants_90d: h.applicants_90d,
            open: h.open,
        })
        .collect();
    let tomorrow = plus_days(today, 1);
    let on = |day: NaiveDate| deadlines.iter().filter(|i| i.date == day).count() as i64;
    Ok(Json(Overview {
        today,
        counts: OverviewCounts {
            mine: queue_counts(&db, Some(assignee)).await?,
            all: queue_counts(&db, None).await?,
        },
        nearest_reply_due: first_open.map(|d| app.reply_due(d)),
        take_now: queue_rows(&db, &app, &take).await?,
        day: OverviewDay {
            visits: trips.points.len() as i64,
            visits_km: trips.km_straight,
            deadlines_overdue: deadlines.iter().filter(|i| i.date < today).count() as i64,
            deadlines_today: on(today),
            deadlines_tomorrow: on(tomorrow),
            next_deadline: deadlines.iter().find(|i| i.date >= today).cloned(),
        },
        incoming: Incoming {
            from: start,
            to: today,
            total: days.iter().map(|d| d.n).sum(),
            total_before: days.iter().map(|d| d.before).sum(),
            days,
        },
        hot_houses: hot,
    }))
}
