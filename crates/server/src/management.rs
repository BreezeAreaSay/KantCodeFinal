use axum::{Json, extract::{Path, Query, State}};
use inspector_dto::{
    DepartmentAppeal, DepartmentAppeals, DepartmentMap, DepartmentPoint, DepartmentRow, DepartmentStats, DepartmentSummary,
    DistrictInspector, DistrictStat, DistrictsResponse, InspectorAppeal, InspectorDetail, InspectorId, InspectorKnm,
    InspectorKnmResult, InspectorPrescription,
};
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::{
    app::{ACTIVE_PRESCRIPTION, AppState},
    db,
    error::ApiResult,
    params::path_int,
    territory,
};

use inspector_domain::districts::{DISTRICTS, label as district_label, locate as district};

pub async fn stats(State(app): State<AppState>) -> ApiResult<Json<DepartmentStats>> {
    let mut db = app.pool.get().await?;
    let tx = db.build_transaction().read_only(true).isolation_level(tokio_postgres::IsolationLevel::RepeatableRead).start().await?;
    let district_rows = tx.query(
        "select coalesce(h.municipality, '') as house_code, coalesce(h.territory, '') as territory,
                coalesce(a.municipality, '') as code, coalesce(a.address, h.address, '') as address,
                count(*) as total, count(*) filter(where a.is_open) as open
           from appeals a left join houses h on h.id=a.house_id group by 1,2,3,4",
        &[],
    ).await?;
    let rows = tx.query(
        "select 'company' as kind, coalesce(c.name, 'УК не определена') as name,
                c.inn, count(a.id) as total, count(a.id) filter(where a.is_open) as open
           from appeals a left join houses h on h.id=a.house_id
           left join companies c on c.inn=h.uk_inn group by c.inn,c.name
         union all
         select 'inspector', coalesce(i.name, 'Без исполнителя'), null::text, count(a.id),
                count(a.id) filter(where a.is_open and a.stage = 'inspector')
           from inspectors i full join appeals a on a.assignee=i.id group by i.id,i.name
         order by kind,total desc,name",
        &[],
    ).await?;
    tx.commit().await?;
    let mut counts = [(0i64, 0i64); DISTRICTS.len() + 1];
    for row in district_rows {
        let index = district(row.try_get("house_code")?, row.try_get("territory")?,
            row.try_get("code")?, row.try_get("address")?).unwrap_or(DISTRICTS.len());
        counts[index].0 += row.try_get::<_, i64>("total")?;
        counts[index].1 += row.try_get::<_, i64>("open")?;
    }
    let mut districts: Vec<_> = DISTRICTS.iter().zip(counts).map(|(&(prefix, name, _, _), (total, open))| {
        DepartmentRow { name: district_label(prefix, name), company_inn: None, total, open, closed: total - open }
    }).collect();
    districts.sort_by_key(|row| Reverse(row.total));
    let (total, open) = counts[DISTRICTS.len()];
    if total > 0 {
        districts.push(DepartmentRow {
            name: "Округ не определён".into(), company_inn: None, total, open, closed: total - open,
        });
    }
    let mut stats = DepartmentStats { districts, companies: Vec::new(), inspectors: Vec::new() };
    for row in rows {
        let total: i64 = row.try_get("total")?;
        let open: i64 = row.try_get("open")?;
        let row_data = DepartmentRow {
            name: row.try_get("name")?,
            company_inn: row.try_get("inn")?,
            total,
            open,
            closed: total - open,
        };
        match row.try_get::<_, &str>("kind")? {
            "company" => stats.companies.push(row_data),
            _ => stats.inspectors.push(row_data),
        }
    }
    Ok(Json(stats))
}

/// `GET /api/management/districts`: обращения по округам за 12 месяцев и открытые сейчас, с населением.
pub async fn districts(State(app): State<AppState>) -> ApiResult<Json<DistrictsResponse>> {
    let mut db = app.pool.get().await?;
    let tx = db.build_transaction().read_only(true).isolation_level(tokio_postgres::IsolationLevel::RepeatableRead).start().await?;
    let today = db::today_of(&tx).await?;
    let pools = territory::load_pools(&tx).await?;
    let rows = tx.query(
        "select coalesce(h.municipality, '') as house_code, coalesce(h.territory, '') as territory,
                coalesce(a.municipality, '') as code, coalesce(a.address, h.address, '') as address,
                case when a.is_open and a.stage = 'inspector' then a.assignee end as assignee,
                count(*) as total,
                count(*) filter (where a.received > $1::date - 365 and a.received <= $1::date) as year,
                count(*) filter (where a.is_open) as open,
                count(*) filter (where a.is_open and s.severity >= 2) as urgent
           from appeals a left join houses h on h.id = a.house_id
           left join appeal_state s on s.appeal_id = a.id
          group by 1, 2, 3, 4, 5",
        &[&today],
    ).await?;
    tx.commit().await?;
    #[derive(Default)]
    struct Sum { total: i64, year: i64, open: i64, urgent: i64, by: BTreeMap<InspectorId, i64> }
    let mut sums: Vec<Sum> = (0..=DISTRICTS.len()).map(|_| Sum::default()).collect();
    for row in rows {
        let index = district(row.try_get("house_code")?, row.try_get("territory")?,
            row.try_get("code")?, row.try_get("address")?).unwrap_or(DISTRICTS.len());
        let sum = &mut sums[index];
        let open: i64 = row.try_get("open")?;
        sum.total += row.try_get::<_, i64>("total")?;
        sum.year += row.try_get::<_, i64>("year")?;
        sum.open += open;
        sum.urgent += row.try_get::<_, i64>("urgent")?;
        if let Some(id) = row.try_get::<_, Option<InspectorId>>("assignee")?
            && open > 0
        {
            *sum.by.entry(id).or_default() += open;
        }
    }
    let unknown_year = sums.pop().map_or(0, |sum| sum.year);
    let districts = DISTRICTS.iter().zip(sums).map(|(&(prefix, name, _, population), sum)| {
        let mut inspectors: Vec<_> = sum.by.into_iter().map(|(id, open)| DistrictInspector { id, open }).collect();
        inspectors.sort_by_key(|i| (Reverse(i.open), i.id));
        DistrictStat {
            code: prefix.into(),
            name: if prefix == "27701" { "Калининград".into() } else { name.into() },
            full_name: district_label(prefix, name),
            population,
            year: sum.year,
            open: sum.open,
            urgent: sum.urgent,
            total: sum.total,
            inspectors,
            assigned: pools.get(prefix).cloned().unwrap_or_default(),
        }
    }).collect();
    Ok(Json(DistrictsResponse { today, districts, unknown_year }))
}

#[derive(Deserialize)]
pub struct AppealQuery {
    page: Option<u32>,
    open: Option<bool>,
}

pub async fn appeals(State(app): State<AppState>, Query(query): Query<AppealQuery>) -> ApiResult<Json<DepartmentAppeals>> {
    const SIZE: i64 = 50;
    let db = app.pool.get().await?;
    let offset = i64::from(query.page.unwrap_or(0)) * SIZE;
    let rows = db.query(
        "select a.id,a.received,a.address,a.problem_code,a.subsubject,a.is_open,
                case when a.is_open and a.stage = 'admin' then 'У администратора' else i.name end as name
         from appeals a left join inspectors i on i.id=a.assignee
         where ($1::bool is null or a.is_open=$1)
         order by a.received desc,a.id desc limit $2 offset $3",
        &[&query.open, &(SIZE + 1), &offset],
    ).await?;
    let more = rows.len() > SIZE as usize;
    let items = rows.into_iter().take(SIZE as usize).map(|row| {
        Ok(DepartmentAppeal {
            id: row.try_get("id")?,
            received: row.try_get("received")?,
            problem: app.problem_label(row.try_get("problem_code")?, row.try_get("subsubject")?),
            address: row.try_get("address")?,
            inspector: row.try_get("name")?,
            open: row.try_get("is_open")?,
        })
    }).collect::<ApiResult<_>>()?;
    Ok(Json(DepartmentAppeals { items, more }))
}

/// `GET /api/management/summary`: сводные индикаторы отдела.
pub async fn summary(State(app): State<AppState>) -> ApiResult<Json<DepartmentSummary>> {
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let a = db::one(
        &db,
        "select count(*) as in_work,
                count(*) filter (where s.uk_status in ('ждём ответ', 'ответа нет, срок вышел')) as waiting_uk,
                count(*) filter (where s.citizen_status <> 'итоговый ответ' and s.days_left < 0) as citizen_overdue,
                count(*) filter (where s.knm_date between $1 and $1::date + 7) as knm_week
           from appeals a left join appeal_state s on s.appeal_id = a.id where a.is_open",
        &[&today],
    ).await?;
    let p = db::one(
        &db,
        "select count(*) as n from prescriptions where status = any($1) and deadline_date between $2 and $2::date + 7",
        &[&ACTIVE_PRESCRIPTION.as_slice(), &today],
    ).await?;
    Ok(Json(DepartmentSummary {
        today,
        week_end: crate::app::plus_days(today, 7),
        in_work: a.try_get("in_work")?,
        waiting_uk: a.try_get("waiting_uk")?,
        citizen_overdue: a.try_get("citizen_overdue")?,
        knm_week: a.try_get("knm_week")?,
        prescriptions_week: p.try_get("n")?,
    }))
}

/// `GET /api/management/map`: все открытые обращения точками; без координат дома — только в счёте.
pub async fn map(State(app): State<AppState>) -> ApiResult<Json<DepartmentMap>> {
    let db = app.pool.get().await?;
    let rows = db::rows(
        &db,
        "select a.id, case when a.stage = 'inspector' then a.assignee end as assignee, a.address, a.problem_code, a.subsubject, s.severity, s.days_left, h.lat, h.lon
           from appeals a join appeal_state s on s.appeal_id = a.id left join houses h on h.id = a.house_id
          where a.is_open order by a.id",
        &[],
    ).await?;
    let mut points = Vec::with_capacity(rows.len());
    let mut without_coordinates = 0;
    for row in &rows {
        let (lat, lon): (Option<f64>, Option<f64>) = (row.try_get("lat")?, row.try_get("lon")?);
        let (Some(lat), Some(lon)) = (lat, lon) else {
            without_coordinates += 1;
            continue;
        };
        points.push(DepartmentPoint {
            appeal_id: row.try_get("id")?,
            severity: app.severity(row.try_get("severity")?)?.0.get(),
            lat,
            lon,
            label: app.problem_label(row.try_get("problem_code")?, row.try_get("subsubject")?),
            address: row.try_get("address")?,
            days_left: row.try_get("days_left")?,
            inspector: row.try_get("assignee")?,
        });
    }
    Ok(Json(DepartmentMap { points, without_coordinates }))
}

/// Сколько обращений инспектора показывает раскрытая строка таблицы.
const FIRST_APPEALS: i64 = 10;

/// `GET /api/management/inspectors/{id}`: открытые обращения, действующие предписания и плановые КНМ инспектора.
pub async fn inspector(State(app): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<InspectorDetail>> {
    let id = crate::params::inspector_id(path_int(&id, "Номер специалиста")?);
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let appeals_total: i64 = db::one(&db, "select count(*) as n from appeals where is_open and stage = 'inspector' and assignee = $1", &[&id]).await?.try_get("n")?;
    let appeals = db::rows(
        &db,
        "select a.id, a.address, a.problem_code, a.subsubject, s.severity, s.days_left
           from appeals a join appeal_state s on s.appeal_id = a.id
          where a.is_open and a.stage = 'inspector' and a.assignee = $1 order by s.score desc, a.id limit $2",
        &[&id, &FIRST_APPEALS],
    ).await?
    .iter()
    .map(|r| Ok(InspectorAppeal {
        id: r.try_get("id")?,
        problem: app.problem_label(r.try_get("problem_code")?, r.try_get("subsubject")?),
        address: r.try_get("address")?,
        severity: app.severity(r.try_get("severity")?)?.0,
        days_left: r.try_get("days_left")?,
    }))
    .collect::<ApiResult<Vec<_>>>()?;
    let prescriptions = db::rows(
        &db,
        &format!("{PRESCRIPTIONS} where p.inspector = $1 and p.status = any($2) order by p.deadline_date nulls last, p.id"),
        &[&id, &ACTIVE_PRESCRIPTION.as_slice()],
    ).await?
    .iter()
    .map(prescription_row)
    .collect::<ApiResult<Vec<_>>>()?;
    // выданные за неделю: включая уже закрытые («исполнено», «не исполнено»); демо-записи не в счёт — их «выдал» загрузчик
    let issued_week = db::rows(
        &db,
        &format!("{PRESCRIPTIONS} where p.inspector = $1 and not p.is_demo and p.issued_date > $2::date - 7 and p.issued_date <= $2 order by p.issued_date desc, p.id desc"),
        &[&id, &today],
    ).await?
    .iter()
    .map(prescription_row)
    .collect::<ApiResult<Vec<_>>>()?;
    let knm_results_week = db::rows(
        &db,
        "select e.appeal_id, (e.payload->>'date')::date as day, coalesce((e.payload->>'violation')::boolean, false) as violation,
                a.address, a.problem_code, a.subsubject
           from events e join appeals a on a.id = e.appeal_id
          where e.type = 'knm_done' and e.author = $1 and (e.payload->>'date')::date > $2::date - 7 and (e.payload->>'date')::date <= $2
          order by day desc, e.id desc",
        &[&id, &today],
    ).await?
    .iter()
    .map(|r| Ok(InspectorKnmResult {
        appeal_id: r.try_get("appeal_id")?,
        date: r.try_get("day")?,
        violation: r.try_get("violation")?,
        address: r.try_get("address")?,
        problem: app.problem_label(r.try_get("problem_code")?, r.try_get("subsubject")?),
    }))
    .collect::<ApiResult<Vec<_>>>()?;
    let knm = db::rows(
        &db,
        "select a.id, s.knm_date, a.address, a.problem_code, a.subsubject
           from appeal_state s join appeals a on a.id = s.appeal_id
          where a.is_open and a.stage = 'inspector' and a.assignee = $1 and s.knm_date >= $2 order by s.knm_date, a.id",
        &[&id, &today],
    ).await?
    .iter()
    .map(|r| Ok(InspectorKnm {
        appeal_id: r.try_get("id")?,
        date: r.try_get("knm_date")?,
        address: r.try_get("address")?,
        problem: app.problem_label(r.try_get("problem_code")?, r.try_get("subsubject")?),
    }))
    .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(InspectorDetail { appeals, appeals_total, prescriptions, knm, issued_week, knm_results_week }))
}

const PRESCRIPTIONS: &str = "select p.id, p.number, p.house_id, h.address, p.violation_type, p.deadline_date, p.check_date, p.status, p.is_demo,
        p.appeal_id, p.issued_date
   from prescriptions p left join houses h on h.id = p.house_id";

fn prescription_row(r: &tokio_postgres::Row) -> ApiResult<InspectorPrescription> {
    Ok(InspectorPrescription {
        id: r.try_get("id")?,
        number: r.try_get("number")?,
        house_id: r.try_get("house_id")?,
        address: r.try_get("address")?,
        violation: r.try_get("violation_type")?,
        deadline: r.try_get("deadline_date")?,
        check_date: r.try_get("check_date")?,
        status: r.try_get("status")?,
        demo: r.try_get("is_demo")?,
        appeal_id: r.try_get("appeal_id")?,
        issued: r.try_get("issued_date")?,
    })
}
