//! Нагрузка по специалистам и перераспределение: предложение, что передать, и сама передача.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use deadpool_postgres::GenericClient;
use inspector_domain::districts::{chain_order, index_of, short_name};
use inspector_domain::workload::plan;
use inspector_dto::{
    EventType, InspectorId, InspectorLoad, LoadAfter, LoadApplyBody, LoadApplyResponse, LoadMove,
    LoadResponse, LoadSuggestion, SuggestedMove,
};
use serde_json::json;

use crate::app::{ACTIVE_PRESCRIPTION, AppState, round1};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::events::record_event;
use crate::params::{Body, inspector_id};
use crate::recompute::recompute;
use crate::territory::{self, LOCATE_COLUMNS};

/// Сколько открытых обращений у каждого специалиста, по номерам.
pub async fn open_by_inspector(db: &impl GenericClient) -> ApiResult<Vec<(InspectorId, i64)>> {
    db::rows(
        db,
        "select i.id, count(a.id) as open from inspectors i
           left join appeals a on a.assignee = i.id and a.is_open and a.stage = 'inspector' group by i.id order by i.id",
        &[],
    )
    .await?
    .iter()
    .map(|r| Ok((r.try_get("id")?, r.try_get("open")?)))
    .collect()
}

/// Среднее число открытых обращений на специалиста, до десятых.
fn average(total: i64, inspectors: usize) -> f64 {
    total as f64 / inspectors.max(1) as f64
}

/// `GET /api/load`: нагрузка по специалистам.
pub async fn load(State(app): State<AppState>) -> ApiResult<Json<LoadResponse>> {
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let rows = db::rows(
        &db,
        "select i.id, i.name,
                count(a.id) as open, count(a.id) filter (where s.severity >= 2) as urgent,
                count(a.id) filter (where s.days_left <= 5) as reply_soon,
                count(a.id) filter (where s.knm_date is not null) as knm,
                count(a.id) filter (where s.knm_date between $1 and $1::date + 7) as knm_7d
           from inspectors i left join appeals a on a.assignee = i.id and a.is_open and a.stage = 'inspector'
           left join appeal_state s on s.appeal_id = a.id group by i.id, i.name order by i.id",
        &[&today],
    )
    .await?;
    // действующие предписания по инспекторам
    let mut prescriptions: HashMap<InspectorId, i64> = HashMap::new();
    for r in db::rows(
        &db,
        "select inspector, count(*) n from prescriptions where inspector is not null and status = any($1) group by 1",
        &[&ACTIVE_PRESCRIPTION.as_slice()],
    )
    .await?
    {
        prescriptions.insert(r.try_get("inspector")?, r.try_get("n")?);
    }
    // за какими округами закреплён: по цепочке соседей
    let pools = territory::load_pools(&db).await?;
    let mut districts: HashMap<InspectorId, Vec<String>> = HashMap::new();
    for (code, who) in &pools {
        for &id in who {
            districts.entry(id).or_default().push(code.clone());
        }
    }
    for list in districts.values_mut() {
        list.sort_by_key(|code| chain_order(code));
        *list = list.iter().filter_map(|code| index_of(code)).map(short_name).collect();
    }
    // выезды на неделю вперёд: проверки предписаний и контрольные мероприятия
    let mut visits: HashMap<Option<InspectorId>, i64> = HashMap::new();
    for r in db::rows(
        &db,
        "select inspector, count(*) n from prescriptions where check_date between $1 and $2::date + 7 and status in ('действует', 'срок истёк, проверка не проведена') group by 1",
        &[&today, &today],
    )
    .await?
    {
        visits.insert(r.try_get("inspector")?, r.try_get("n")?);
    }
    for r in db::rows(
        &db,
        "select a.assignee, count(*) n from appeal_state s join appeals a on a.id = s.appeal_id
           where a.is_open and a.stage = 'inspector' and s.knm_date between $1 and $2::date + 7 group by 1",
        &[&today, &today],
    )
    .await?
    {
        *visits.entry(r.try_get("assignee")?).or_default() += r.try_get::<_, i64>("n")?;
    }
    // за неделю: выданные предписания и итоги контрольных мероприятий (день итога — в `payload.date`)
    let mut issued: HashMap<InspectorId, i64> = HashMap::new();
    for r in db::rows(
        &db,
        "select inspector, count(*) n from prescriptions
          where inspector is not null and not is_demo and issued_date > $1::date - 7 and issued_date <= $1 group by 1",
        &[&today],
    )
    .await?
    {
        issued.insert(r.try_get("inspector")?, r.try_get("n")?);
    }
    let mut knm_done: HashMap<InspectorId, (i64, i64)> = HashMap::new();
    for r in db::rows(
        &db,
        "select author, count(*) n, count(*) filter (where coalesce((payload->>'violation')::boolean, false)) as violations
           from events where type = 'knm_done' and author is not null
            and (payload->>'date')::date > $1::date - 7 and (payload->>'date')::date <= $1 group by 1",
        &[&today],
    )
    .await?
    {
        knm_done.insert(r.try_get("author")?, (r.try_get("n")?, r.try_get("violations")?));
    }
    let mut inspectors = Vec::with_capacity(rows.len());
    for r in &rows {
        let id: InspectorId = r.try_get("id")?;
        inspectors.push(InspectorLoad {
            id,
            name: r.try_get("name")?,
            open: r.try_get("open")?,
            urgent: r.try_get("urgent")?,
            reply_soon: r.try_get("reply_soon")?,
            knm: r.try_get("knm")?,
            visits_7d: visits.get(&Some(id)).copied().unwrap_or(0),
            overloaded: false,
            districts: districts.remove(&id).unwrap_or_default(),
            prescriptions: prescriptions.get(&id).copied().unwrap_or(0),
            knm_7d: r.try_get("knm_7d")?,
            issued_7d: issued.get(&id).copied().unwrap_or(0),
            knm_done_7d: knm_done.get(&id).map_or(0, |d| d.0),
            knm_violations_7d: knm_done.get(&id).map_or(0, |d| d.1),
        });
    }
    let avg = average(inspectors.iter().map(|i| i.open).sum(), inspectors.len());
    for i in &mut inspectors {
        i.overloaded = i.open as f64 > 1.5 * avg && i.open >= 10;
    }
    Ok(Json(LoadResponse {
        today,
        average_open: round1(avg),
        inspectors,
    }))
}

/// Обращение, которое можно передать: работа по нему не начата.
struct Movable {
    id: i64,
    address: Option<String>,
    problem_label: String,
    severity: i32,
    days_left: i32,
    /// Округ обращения: получателя ищут сначала среди закреплённых за ним.
    district: Option<&'static str>,
}

/// `GET /api/load/suggest`: что передать от перегруженных специалистов и кому. Ничего не меняет.
pub async fn load_suggest(State(app): State<AppState>) -> ApiResult<Json<LoadSuggestion>> {
    let db = app.pool.get().await?;
    let open_now = open_by_inspector(&db).await?;
    let pools = territory::load_pools(&db).await?;
    let mut movable: HashMap<InspectorId, Vec<Movable>> = HashMap::new();
    // передаём только то, по чему работа не начата; порядок — сначала лёгкие и те, у которых срок дальше
    for r in db::rows(
        &db,
        &format!("select a.id, a.assignee, a.address, a.problem_code, a.subsubject, s.severity, s.days_left, {LOCATE_COLUMNS}
           from appeal_state s join appeals a on a.id = s.appeal_id left join houses h on h.id = a.house_id
           where a.is_open and a.stage = 'inspector' and s.knm_date is null and s.uk_status = 'нет запроса' and s.citizen_status = 'нет ответа'
           order by s.severity, s.days_left desc, a.id"),
        &[],
    )
    .await?
    {
        let Some(assignee) = r.try_get::<_, Option<InspectorId>>("assignee")? else {
            continue;
        };
        movable.entry(assignee).or_default().push(Movable {
            id: r.try_get("id")?,
            address: r.try_get("address")?,
            problem_label: app.problem_label(r.try_get("problem_code")?, r.try_get("subsubject")?),
            severity: r.try_get("severity")?,
            days_left: r.try_get("days_left")?,
            district: territory::row_district(&r)?,
        });
    }
    // получатель — сначала из закреплённых за округом обращения, потом из любых свободных
    let res = plan(&open_now, &movable, |m| territory::pool(&pools, m.district));
    let moves = res
        .moves
        .iter()
        .map(|m| {
            Ok(SuggestedMove {
                appeal_id: m.appeal.id,
                from: m.from,
                to: m.to,
                address: m.appeal.address.clone(),
                problem_label: m.appeal.problem_label.clone(),
                severity: app.severity(m.appeal.severity)?.0,
                days_left: m.appeal.days_left,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(LoadSuggestion {
        average_open: round1(average(
            open_now.iter().map(|&(_, open)| open).sum(),
            open_now.len(),
        )),
        limit: res.limit,
        total: moves.len() as i64,
        from: res.from,
        after: LoadAfter {
            min: res.after_min,
            max: res.after_max,
        },
        moves,
    }))
}

fn parse_body(body: &Body) -> ApiResult<LoadApplyBody> {
    let moves = body
        .list("moves")?
        .iter()
        .map(|item| {
            let item = Body::of(item, "Поле moves: в списке")?;
            Ok(LoadMove {
                appeal_id: item.int("appeal_id")?,
                to: inspector_id(item.int("to")?),
            })
        })
        .collect::<ApiResult<_>>()?;
    Ok(LoadApplyBody {
        moves,
        author: body.int_opt("author")?.map(inspector_id),
    })
}

/// `POST /api/load/apply`: передать обращения другим специалистам одной операцией.
pub async fn load_apply(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<inspector_dto::Account>,
    body: Body,
) -> ApiResult<Json<LoadApplyResponse>> {
    let body = parse_body(&body)?;
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let ids: Vec<i64> = body.moves.iter().map(|m| m.appeal_id).collect();
    let mut appeals: HashMap<i64, Option<i64>> = HashMap::new();
    for r in db::rows(
        &tx,
        "select id, house_id from appeals where id = any($1)",
        &[&ids],
    )
    .await?
    {
        appeals.insert(r.try_get("id")?, r.try_get("house_id")?);
    }
    let mut inspectors: Vec<InspectorId> = Vec::new();
    for r in db::rows(&tx, "select id from inspectors", &[]).await? {
        inspectors.push(r.try_get("id")?);
    }
    // сначала проверяем весь список: передача идёт одной операцией, наполовину она не выполняется
    for m in &body.moves {
        if !appeals.contains_key(&m.appeal_id) {
            return Err(ApiError::not_found(format!(
                "Обращение № {} не найдено",
                m.appeal_id
            )));
        }
        if !inspectors.contains(&m.to) {
            return Err(ApiError::bad_request(format!("Специалиста № {} нет", m.to)));
        }
    }
    for m in &body.moves {
        let house_id = appeals.get(&m.appeal_id).copied().flatten();
        record_event(
            &tx,
            &app,
            (m.appeal_id, house_id),
            EventType::Assigned,
            &json!({"inspector": m.to, "manager_login": account.login}),
            None,
            today,
        )
        .await?;
    }
    recompute(&tx, &app, Some(&ids), today).await?;
    tx.commit().await?;
    Ok(Json(LoadApplyResponse {
        moved: body.moves.len() as i64,
    }))
}
