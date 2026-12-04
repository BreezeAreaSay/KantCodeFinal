use axum::{Json, extract::{Query, State}};
use inspector_dto::{DepartmentAppeal, DepartmentAppeals, DepartmentRow, DepartmentStats};
use serde::Deserialize;

use crate::{app::AppState, error::ApiResult};

pub async fn stats(State(app): State<AppState>) -> ApiResult<Json<DepartmentStats>> {
    let db = app.pool.get().await?;
    let rows = db.query(
        "select 'district' as kind,
                coalesce(nullif(h.territory,''), case
                    when a.municipality='27701000' then 'Городской'
                    else nullif(a.municipality,'') end, 'Район не указан') as name,
                null::text as inn, count(*) as total, count(*) filter(where a.is_open) as open
           from appeals a left join houses h on h.id=a.house_id group by 2
         union all
         select 'company', coalesce(c.name, 'УК не определена'), c.inn, count(a.id), count(a.id) filter(where a.is_open)
           from appeals a left join houses h on h.id=a.house_id
           left join companies c on c.inn=h.uk_inn group by c.inn,c.name
         union all
         select 'inspector', coalesce(i.name, 'Без исполнителя'), null::text, count(a.id),
                count(a.id) filter(where a.is_open)
           from inspectors i full join appeals a on a.assignee=i.id group by i.id,i.name
         order by kind,total desc,name",
        &[],
    ).await?;
    let mut stats = DepartmentStats { districts: Vec::new(), companies: Vec::new(), inspectors: Vec::new() };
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
            "district" => stats.districts.push(row_data),
            "company" => stats.companies.push(row_data),
            _ => stats.inspectors.push(row_data),
        }
    }
    Ok(Json(stats))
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
        "select a.id,a.received,a.address,a.problem_code,a.subsubject,a.is_open,i.name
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
