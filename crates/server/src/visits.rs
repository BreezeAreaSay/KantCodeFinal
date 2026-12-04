//! Выезды на день: проверки предписаний и контрольные мероприятия в порядке объезда.

use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::route::plan_route;
use inspector_dto::{InspectorId, LatLon, VisitKind, VisitPoint, VisitsResponse};

use crate::app::{App, AppState};
use crate::db;
use crate::error::ApiResult;
use crate::params::{Query, inspector_id};

/// Центр Калининграда: отсюда считаем объезд, если своя точка старта не задана.
const CITY_CENTER: (f64, f64) = (54.7195, 20.4985);

/// Выезды на день: дома с координатами — в порядке объезда, остальные — в конце списка по адресу.
pub async fn visits_of(
    db: &impl GenericClient,
    app: &App,
    day: NaiveDate,
    inspector: Option<InspectorId>,
    start: (Option<f64>, Option<f64>),
    round_trip: bool,
) -> ApiResult<VisitsResponse> {
    let configured = app.settings.start();
    let (start, start_default) = match (start.0.or(configured.0), start.1.or(configured.1)) {
        (Some(lat), Some(lon)) => ((lat, lon), false),
        _ => (CITY_CENTER, true),
    };
    // специалиста № 0 нет: такой номер, как и пустой, значит «все»
    let inspector = inspector.filter(|&i| i != 0);
    let mut points = Vec::new();
    const CHECKS: &str = "select p.id, p.violation_type, p.is_demo, p.inspector, p.appeal_id, h.id as house_id, h.address, h.lat, h.lon from prescriptions p join houses h on h.id = p.house_id
        where p.check_date = $1 and p.status in ('действует', 'срок истёк, проверка не проведена') ";
    let checks = match &inspector {
        Some(i) => db::rows(db, &format!("{CHECKS}and p.inspector = $2"), &[&day, i]).await?,
        None => db::rows(db, CHECKS, &[&day]).await?,
    };
    for r in &checks {
        points.push(VisitPoint {
            kind: VisitKind::PrescriptionCheck,
            title: r.try_get("violation_type")?,
            prescription_id: Some(r.try_get("id")?),
            appeal_id: r.try_get("appeal_id")?,
            house_id: Some(r.try_get("house_id")?),
            address: r.try_get("address")?,
            lat: r.try_get("lat")?,
            lon: r.try_get("lon")?,
            demo: Some(r.try_get("is_demo")?),
            inspector: r.try_get("inspector")?,
            // проверка предписания назначена на свой день и срочной не бывает: срочность — у обращений
            priority: 3,
            priority_reason: None,
        });
    }
    const KNM: &str = "select a.id, a.subsubject, a.assignee, s.severity, h.id as house_id, coalesce(h.address, a.address) as address, h.lat, h.lon from appeal_state s join appeals a on a.id = s.appeal_id
        left join houses h on h.id = a.house_id where a.stage = 'inspector' and s.knm_date = $1 ";
    let knm = match &inspector {
        Some(i) => db::rows(db, &format!("{KNM}and a.assignee = $2"), &[&day, i]).await?,
        None => db::rows(db, KNM, &[&day]).await?,
    };
    for r in &knm {
        // проверка по обращению: авария или угроза жизни — срочно, «нет услуги» — раньше остальных
        let severity: i32 = r.try_get("severity")?;
        let (priority, priority_reason) = match severity {
            3.. => (1, Some(app.types.severity_label(severity).to_string())),
            2 => (2, Some(app.types.severity_label(severity).to_string())),
            _ => (3, None),
        };
        points.push(VisitPoint {
            kind: VisitKind::Knm,
            title: r.try_get("subsubject")?,
            prescription_id: None,
            appeal_id: Some(r.try_get("id")?),
            house_id: r.try_get("house_id")?,
            address: r.try_get("address")?,
            lat: r.try_get("lat")?,
            lon: r.try_get("lon")?,
            demo: None,
            inspector: r.try_get("assignee")?,
            priority,
            priority_reason,
        });
    }
    // порядок считаем по домам с координатами; остальные встают в конец списка
    let total = points.len();
    let (located, mut unknown): (Vec<VisitPoint>, Vec<VisitPoint>) = points
        .into_iter()
        .partition(|p| p.lat.is_some() && p.lon.is_some());
    unknown.sort_by(|a, b| {
        a.address
            .as_deref()
            .unwrap_or("")
            .cmp(b.address.as_deref().unwrap_or(""))
    });
    let (mut km, mut note) = (None, None);
    let mut ordered = Vec::with_capacity(total);
    if !located.is_empty() {
        let stops: Vec<((f64, f64), u8)> = located
            .iter()
            .filter_map(|p| Some((p.lat.zip(p.lon)?, p.priority)))
            .collect();
        let route = plan_route(start, &stops, round_trip);
        let mut located: Vec<Option<VisitPoint>> = located.into_iter().map(Some).collect();
        ordered.extend(
            route
                .order
                .iter()
                .filter_map(|&i| located.get_mut(i).and_then(Option::take)),
        );
        km = Some(route.km);
        if !unknown.is_empty() {
            note = Some(format!(
                "Без координат: {}. Эти адреса стоят в конце списка и в маршрут не входят.",
                unknown.len()
            ));
        }
    } else if total > 0 {
        note = Some("Порядок не оптимизирован: нужны координаты домов и точка старта".to_string());
    }
    ordered.extend(unknown);
    Ok(VisitsResponse {
        day,
        ordered: km.is_some(),
        km_straight: km,
        points: ordered,
        start: Some(LatLon {
            lat: start.0,
            lon: start.1,
        }),
        start_default,
        round_trip,
        note,
    })
}

/// `GET /api/visits`: выезды на день и порядок объезда.
pub async fn visits(State(app): State<AppState>, q: Query) -> ApiResult<Json<VisitsResponse>> {
    let day = q.date("day")?;
    let inspector = q.int("inspector")?.map(inspector_id);
    let start = (q.float("start_lat")?, q.float("start_lon")?);
    // по умолчанию маршрут — круг с возвратом в точку старта
    let round_trip = if q.text("round_trip").is_some() { q.flag("round_trip")? } else { true };
    let db = app.pool.get().await?;
    let day = match day {
        Some(day) => day,
        None => db::today_of(&db).await?,
    };
    Ok(Json(visits_of(&db, &app, day, inspector, start, round_trip).await?))
}

/// Количество назначений, включая обращения без привязанного дома.
pub async fn visit_count(db: &impl GenericClient, inspector: InspectorId, day: NaiveDate, except: Option<i64>) -> ApiResult<i64> {
    let row = db::one(db, "select (select count(*) from appeal_state s join appeals a on a.id = s.appeal_id where a.assignee = $1 and s.knm_date = $2 and ($3::bigint is null or a.id <> $3)) + (select count(*) from prescriptions p where p.inspector = $1 and p.check_date = $2 and p.status in ('действует', 'срок истёк, проверка не проведена')) as n", &[&inspector, &day, &except]).await?;
    Ok(row.try_get("n")?)
}

/// Первый рабочий день не раньше `from`, на который у инспектора ещё нет трёх выездов. День блокируется до конца
/// транзакции, поэтому две одновременные выдачи не займут один последний выезд.
pub async fn first_free_day(db: &impl GenericClient, inspector: InspectorId, from: NaiveDate) -> ApiResult<NaiveDate> {
    // `add_workdays` не включает день, от которого считает: от вчера — значит первый рабочий день не раньше `from`
    let mut day = inspector_domain::letters::add_workdays(from.pred_opt().unwrap_or(from), 1);
    for _ in 0..800 {
        crate::events::lock_visit_day(db, inspector, day).await?;
        if visit_count(db, inspector, day, None).await? < 3 {
            return Ok(day);
        }
        day = inspector_domain::letters::add_workdays(day, 1);
    }
    Err(crate::error::ApiError::bad_request("У инспектора нет свободных дней для проверки исполнения на ближайшие два года"))
}

/// Дни с числом назначенных выездов в заданном интервале.
pub async fn free_days(State(app): State<AppState>, q: Query) -> ApiResult<Json<serde_json::Value>> {
    let inspector = inspector_id(q.required_int("inspector")?);
    if inspector <= 0 { return Err(crate::error::ApiError::bad_request("Укажите инспектора")); }
    let from = q.date("from")?.ok_or_else(|| crate::error::ApiError::bad_request("Укажите начало периода"))?;
    let to = q.date("to")?.ok_or_else(|| crate::error::ApiError::bad_request("Укажите конец периода"))?;
    if to < from || (to - from).num_days() > 730 { return Err(crate::error::ApiError::bad_request("Период должен составлять не более 731 дня")); }
    let db = app.pool.get().await?;
    let rows = db::rows(&db, "select day, count(*)::bigint as n from (select s.knm_date as day from appeal_state s join appeals a on a.id = s.appeal_id where a.assignee = $1 and s.knm_date between $2 and $3 union all select p.check_date from prescriptions p where p.inspector = $1 and p.check_date between $2 and $3 and p.status in ('действует', 'срок истёк, проверка не проведена')) v group by day order by day", &[&inspector, &from, &to]).await?;
    let mut days = Vec::new();
    let mut full = std::collections::HashSet::new();
    for row in rows {
        let day: NaiveDate = row.try_get("day")?;
        let count: i64 = row.try_get("n")?;
        if count >= 3 { full.insert(day); }
        days.push(serde_json::json!({"date": day, "count": count, "full": count >= 3}));
    }
    // ближайший свободный рабочий день по производственному календарю: интерфейс не читает календарь сам,
    // файла `config/holidays.json` в браузере нет
    let mut nearest = None;
    let mut day = inspector_domain::letters::add_workdays(from.pred_opt().unwrap_or(from), 1);
    while day <= to {
        if !full.contains(&day) { nearest = Some(day); break; }
        day = inspector_domain::letters::add_workdays(day, 1);
    }
    Ok(Json(serde_json::json!({"inspector": inspector, "from": from, "to": to, "days": days, "nearest": nearest})))
}
