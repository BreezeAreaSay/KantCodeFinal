//! Действия инспектора по обращению: запись в журнал, изменение самого обращения и пересчёт состояния.

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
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
            if !truthy(payload.get("date")) {
                return Err(ApiError::bad_request(
                    "Для контрольного мероприятия нужна дата: payload.date",
                ));
            }
            // прежний сервер на дате не по форме падал с кодом 500
            due = Some(iso_date(payload.get("date")).ok_or_else(|| {
                ApiError::bad_request(
                    "Дата контрольного мероприятия не разобрана: нужна ГГГГ-ММ-ДД",
                )
            })?);
        }
        EventType::Assigned => {
            let inspector = inspector_of(payload).ok_or_else(|| {
                ApiError::bad_request("Для передачи нужен номер специалиста: payload.inspector")
            })?;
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
