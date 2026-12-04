//! Сроки одним списком: ответы заявителям и УК, организация проверки, контрольные мероприятия, предписания.

use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_dto::{ChainStatus, DeadlineItem, DeadlineKind, DeadlinesResponse, InspectorId};

use crate::app::{App, AppState, plus_days};
use crate::db;
use crate::error::ApiResult;
use crate::params::{Query, inspector_id};

/// Сроки по дате: ответы заявителям и УК, проверки, предписания. `until = None` — без горизонта.
pub async fn deadline_items(
    db: &impl GenericClient,
    app: &App,
    today: NaiveDate,
    until: Option<NaiveDate>,
    assignee: Option<InspectorId>,
) -> ApiResult<Vec<DeadlineItem>> {
    let near = |d: NaiveDate| until.is_none_or(|until| d <= until);
    // специалиста № 0 нет: такой номер, как и пустой, значит «все»
    let assignee = assignee.filter(|&a| a != 0);
    let mut items = Vec::new();
    // только обращения этапа «у инспектора»: у обращения на этапе администратора срока проверки инспектору нет
    const APPEALS: &str = "select a.id, a.address, a.received, a.assignee, a.problem_code, a.subsubject, s.uk_due, s.knm_date, s.inspect_due, s.chain_status, s.citizen_status
        from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open and a.stage = 'inspector' ";
    let appeals = match &assignee {
        Some(a) => db::rows(db, &format!("{APPEALS}and a.assignee = $1"), &[a]).await?,
        None => db::rows(db, APPEALS, &[]).await?,
    };
    for r in &appeals {
        let received: NaiveDate = r.try_get("received")?;
        let code: Option<&str> = r.try_get("problem_code")?;
        let item = |date: NaiveDate, kind: DeadlineKind| -> ApiResult<DeadlineItem> {
            Ok(DeadlineItem {
                date,
                kind,
                appeal_id: Some(r.try_get("id")?),
                prescription_id: None,
                house_id: None,
                address: r.try_get("address")?,
                assignee: r.try_get("assignee")?,
                title: Some(app.problem_label(code, r.try_get("subsubject")?)),
                demo: None,
                overdue: date < today,
                days: (date - today).num_days() as i32,
            })
        };
        // срок инспектора: пока проверка не назначена и не проведена; назначена — в списке остаётся сама проверка,
        // проведена — дальше идут предписание и его проверка
        let knm: Option<NaiveDate> = r.try_get("knm_date")?;
        if knm.is_none() && r.try_get::<_, &str>("chain_status")? == ChainStatus::NoChain.as_str() {
            let inspect = app.inspect_due(
                r.try_get("inspect_due")?,
                received,
                code,
                r.try_get("subsubject")?,
            );
            if near(inspect) {
                items.push(item(inspect, DeadlineKind::OrganizeInspection)?);
            }
        }
        let reply = app.reply_due(received);
        if r.try_get::<_, &str>("citizen_status")? != "итоговый ответ" && near(reply) {
            items.push(item(reply, DeadlineKind::CitizenReply)?);
        }
        if let Some(due) = r
            .try_get::<_, Option<NaiveDate>>("uk_due")?
            .filter(|&d| near(d))
        {
            items.push(item(due, DeadlineKind::UkAnswer)?);
        }
        if let Some(knm) = knm.filter(|&d| near(d)) {
            items.push(item(knm, DeadlineKind::Knm)?);
        }
    }
    const PRESCRIPTIONS: &str = "select p.id, p.deadline_date, p.check_date, p.status, p.violation_type, p.inspector, p.is_demo, p.appeal_id, h.id as house_id, h.address
        from prescriptions p left join houses h on h.id = p.house_id
        where p.status in ('действует', 'срок истёк, проверка не проведена') ";
    let prescriptions = match &assignee {
        Some(a) => db::rows(db, &format!("{PRESCRIPTIONS}and p.inspector = $1"), &[a]).await?,
        None => db::rows(db, PRESCRIPTIONS, &[]).await?,
    };
    for r in &prescriptions {
        let item = |date: NaiveDate, kind: DeadlineKind| -> ApiResult<DeadlineItem> {
            Ok(DeadlineItem {
                date,
                kind,
                // предписание, выданное из обращения, ведёт и в него
                appeal_id: r.try_get("appeal_id")?,
                prescription_id: Some(r.try_get("id")?),
                house_id: r.try_get("house_id")?,
                address: r.try_get("address")?,
                assignee: r.try_get("inspector")?,
                title: r.try_get("violation_type")?,
                demo: Some(r.try_get("is_demo")?),
                overdue: date < today,
                days: (date - today).num_days() as i32,
            })
        };
        let active = r.try_get::<_, Option<&str>>("status")? == Some("действует");
        if let Some(deadline) = r
            .try_get::<_, Option<NaiveDate>>("deadline_date")?
            .filter(|&d| active && near(d))
        {
            items.push(item(deadline, DeadlineKind::PrescriptionDeadline)?);
        }
        if let Some(check) = r
            .try_get::<_, Option<NaiveDate>>("check_date")?
            .filter(|&d| near(d))
        {
            items.push(item(check, DeadlineKind::PrescriptionCheck)?);
        }
    }
    // сортировка устойчивая: сроки одного дня остаются в том порядке, в каком их отдала база
    items.sort_by_key(|item| item.date);
    Ok(items)
}

/// `GET /api/deadlines`: все сроки одним списком.
pub async fn deadlines(
    State(app): State<AppState>,
    q: Query,
    axum::Extension(account): axum::Extension<inspector_dto::Account>,
) -> ApiResult<Json<DeadlinesResponse>> {
    let days = q.int("days")?.unwrap_or(14);
    let assignee =
        if account.role == inspector_dto::Role::Inspector {
            Some(account.inspector_id.filter(|id| *id > 0).ok_or_else(|| {
                crate::error::ApiError::bad_request("У инспектора не указан номер")
            })?)
        } else {
            q.int("assignee")?.map(inspector_id)
        };
    let limit = q.int_within("limit", 1000, None, Some(5000))?;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let from = q.date("from")?;
    let until = q.date("until")?.unwrap_or_else(|| plus_days(today, days));
    if from.is_some_and(|from| from > until) {
        return Err(crate::error::ApiError::bad_request("Неверный диапазон дат"));
    }
    let mut items = deadline_items(&db, &app, today, Some(until), assignee).await?;
    if let Some(from) = from {
        items.retain(|item| item.date >= from);
    }
    let (total, overdue) = (items.len(), items.iter().filter(|i| i.overdue).count());
    // отрицательный предел, как срез в Python, отбрасывает столько записей с конца
    let keep = if from.is_some() && q.date("until")?.is_some() && q.int("limit")?.is_none() {
        total
    } else if limit < 0 {
        total.saturating_sub(limit.unsigned_abs() as usize)
    } else {
        limit as usize
    };
    items.truncate(keep);
    Ok(Json(DeadlinesResponse {
        today,
        until,
        total: total as i64,
        overdue: overdue as i64,
        items,
    }))
}
