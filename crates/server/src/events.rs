//! Действия инспектора по обращению: запись в журнал, изменение самого обращения и пересчёт состояния.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Datelike, NaiveDate};
use deadpool_postgres::GenericClient;
use inspector_domain::letters::add_workdays;
use inspector_dto::{AppealDetail, EventType, InspectorId, NewEventBody};
use serde_json::Value;

use crate::app::{App, AppState};
use crate::appeal::appeal_detail;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::params::{Body, inspector_id, path_int};
use crate::recompute::{iso_date, recompute, truthy};

/// Номер специалиста из действия «передано»: число или строка с числом.
fn inspector_of(payload: &Value) -> Option<InspectorId> {
    match payload.get("inspector")? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .map(inspector_id)
}

/// Действие по обращению: меняет само обращение, если нужно, и пишет строку журнала. Состояние пересчитывает вызывающий.
pub async fn record_event(
    db: &impl GenericClient,
    app: &App,
    (appeal_id, house_id): (i64, Option<i64>),
    kind: EventType,
    payload: &Value,
    author: Option<InspectorId>,
    today: NaiveDate,
) -> ApiResult<()> {
    let mut due = None;
    match kind {
        EventType::UkRequestSent | EventType::OmsuRequestSent => {
            due = Some(add_workdays(today, app.types.cfg().uk_answer_days));
        }
        EventType::KnmPlanned => {
            let row = db::one(db, "select a.assignee, s.knm_date from appeals a left join appeal_state s on s.appeal_id = a.id where a.id = $1 for update of a", &[&appeal_id]).await?;
            let old: Option<NaiveDate> = row.try_get("knm_date")?;
            let inspector: Option<InspectorId> = row.try_get("assignee")?;
            if !truthy(payload.get("date")) {
                if old.is_some_and(|d| d >= today && d <= today + chrono::Duration::days(1)) { return Err(ApiError::bad_request("Проверка на сегодня или завтра зафиксирована: отменить её нельзя.")); }
                return Err(ApiError::bad_request("Для контрольного мероприятия нужна дата: payload.date"));
            }
            let date = iso_date(payload.get("date")).ok_or_else(|| {
                ApiError::bad_request(
                    "Дата контрольного мероприятия не разобрана: нужна ГГГГ-ММ-ДД",
                )
            })?;
            validate_knm(today, old, date)?;
            if old != Some(date) {
                let inspector = inspector.ok_or_else(|| ApiError::bad_request("Сначала назначьте инспектора обращения"))?;
                lock_visit_day(db, inspector, date).await?;
                let count = crate::visits::visit_count(db, inspector, date, Some(appeal_id)).await?;
                validate_capacity(count)?;
            }
            due = Some(date);
        }
        EventType::Assigned => {
            let inspector = inspector_of(payload).ok_or_else(|| {
                ApiError::bad_request("Для передачи нужен номер специалиста: payload.inspector")
            })?;
            let row = db::one(db, "select a.assignee, s.knm_date from appeals a left join appeal_state s on s.appeal_id = a.id where a.id = $1 for update of a", &[&appeal_id]).await?;
            let old_inspector: Option<InspectorId> = row.try_get("assignee")?;
            let date: Option<NaiveDate> = row.try_get("knm_date")?;
            if old_inspector != Some(inspector)
                && let Some(date) = date.filter(|date| *date >= today)
            {
                if date <= today + chrono::Duration::days(1) {
                    return Err(ApiError::bad_request("Проверка на сегодня или завтра зафиксирована: передать её другому инспектору нельзя."));
                }
                lock_visit_day(db, inspector, date).await?;
                if crate::visits::visit_count(db, inspector, date, Some(appeal_id)).await? >= 3 {
                    return Err(ApiError::bad_request("У выбранного инспектора на день проверки уже три выезда."));
                }
            }
            db::exec(
                db,
                "update appeals set assignee = $1 where id = $2",
                &[&inspector, &appeal_id],
            )
            .await?;
        }
        EventType::HandedOver => {
            let inspector = inspector_of(payload).ok_or_else(|| {
                ApiError::bad_request("Для передачи инспектору нужен номер специалиста: payload.inspector")
            })?;
            db::exec(
                db,
                "update appeals set assignee = $1, stage = 'inspector' where id = $2",
                &[&inspector, &appeal_id],
            )
            .await?;
        }
        EventType::ProblemChanged => {
            let code = payload.get("code").and_then(Value::as_str);
            let Some(code) = code.filter(|code| app.types.by_code(code).is_some()) else {
                return Err(ApiError::bad_request("Неизвестный тип проблемы"));
            };
            db::exec(
                db,
                "update appeals set problem_code = $1, problem_by = 'инспектор' where id = $2",
                &[&code, &appeal_id],
            )
            .await?;
        }
        EventType::Closed => {
            db::exec(
                db,
                "update appeals set is_open = false, closed_at = $1 where id = $2",
                &[&today, &appeal_id],
            )
            .await?;
        }
        EventType::Reopened => {
            db::exec(
                db,
                "update appeals set is_open = true, closed_at = null, stage = 'inspector' where id = $1",
                &[&appeal_id],
            )
            .await?;
        }
        EventType::UkLetterSent
        | EventType::UkAnswered
        | EventType::AnswerReceived
        | EventType::CitizenAnswered
        | EventType::PriorityAdjusted => {}
    }
    db::exec(
        db,
        "insert into events (appeal_id, house_id, type, payload, author, event_date, due_date) values ($1, $2, $3, $4::jsonb, $5, $6, $7)",
        &[&appeal_id, &house_id, &kind.as_str(), payload, &author, &today, &due],
    )
    .await?;
    Ok(())
}

/// Общая блокировка для назначения, передачи и демоданных; действует до конца транзакции.
pub async fn lock_visit_day(db: &impl GenericClient, inspector: InspectorId, date: NaiveDate) -> ApiResult<()> {
    db::one(db, "select pg_advisory_xact_lock($1, $2)", &[&inspector, &date.num_days_from_ce()]).await?;
    Ok(())
}

fn validate_capacity(count: i64) -> ApiResult<()> {
    if count >= 3 { return Err(ApiError::bad_request("У инспектора на этот день уже три выезда. Выберите другую дату.")); }
    Ok(())
}

fn validate_knm(today: NaiveDate, old: Option<NaiveDate>, new: NaiveDate) -> ApiResult<()> {
    if old.is_some_and(|d| d >= today && d <= today + chrono::Duration::days(1) && d != new) {
        return Err(ApiError::bad_request("Проверка на сегодня или завтра зафиксирована: перенести или отменить её нельзя."));
    }
    if new <= today { return Err(ApiError::bad_request("Дату проверки можно назначить не раньше завтрашнего дня.")); }
    Ok(())
}

/// Тело запроса: вид действия проверяется отдельно — у неизвестного свой текст ошибки и код 400.
fn parse_body(body: &Body) -> ApiResult<NewEventBody> {
    let kind = body.text("type")?;
    let payload = body.object_or_empty("payload")?;
    let author = body.int_opt("author")?.map(inspector_id);
    let Ok(kind) = kind.parse::<EventType>() else {
        let known: Vec<&str> = EventType::ALL.iter().map(|k| k.as_str()).collect();
        return Err(ApiError::bad_request(format!(
            "Неизвестное действие. Доступны: {}",
            known.join(", ")
        )));
    };
    Ok(NewEventBody {
        r#type: kind,
        payload,
        author,
    })
}

/// `POST /api/appeals/{id}/events`: действие инспектора. Ответ — обновлённая карточка обращения.
pub async fn add_event(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<inspector_dto::Account>,
    Path(appeal_id): Path<String>,
    body: Body,
) -> ApiResult<Json<AppealDetail>> {
    let appeal_id = path_int(&appeal_id, "Номер обращения")?;
    let body = parse_body(&body)?;
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let Some(a) = db::opt(
        &tx,
        "select id, house_id from appeals where id = $1",
        &[&appeal_id],
    )
    .await?
    else {
        return Err(ApiError::not_found("Обращение не найдено"));
    };
    let today = db::today_of(&tx).await?;
    record_event(
        &tx,
        &app,
        (appeal_id, a.try_get("house_id")?),
        body.r#type,
        &body.payload,
        account.inspector_id,
        today,
    )
    .await?;
    recompute(&tx, &app, Some(&[appeal_id]), today).await?;
    let detail = appeal_detail(&tx, &app, appeal_id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

#[cfg(test)]
mod visit_rules_tests {
    use super::*;
    #[test]
    fn dates_and_rescheduling() {
        let t = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let d = |n| t + chrono::Duration::days(n);
        assert!(validate_knm(t, None, d(0)).is_err());
        assert!(validate_knm(t, None, d(1)).is_ok());
        assert!(validate_knm(t, Some(d(0)), d(3)).is_err());
        assert!(validate_knm(t, Some(d(1)), d(3)).is_err());
        assert!(validate_knm(t, Some(d(2)), d(3)).is_ok());
        assert!(validate_capacity(2).is_ok());
        assert!(validate_capacity(3).is_err());
    }
}
