//! Действия инспектора по обращению: запись в журнал, изменение самого обращения и пересчёт состояния.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Datelike, NaiveDate};
use deadpool_postgres::GenericClient;
use inspector_domain::letters::add_workdays;
use inspector_dto::{AppealDetail, ChainStatus, EventType, InspectorId, NewEventBody};
use serde_json::{Value, json};

use crate::app::{ACTIVE_PRESCRIPTION, App, AppState, ddmmyyyy};
use crate::appeal::appeal_detail;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::params::{Body, inspector_id, path_int};
use crate::recompute::{appeal_tracks, iso_date, recompute, truthy};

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
    // что ляжет в журнал: сервер дописывает разобранные даты и номера
    let mut stored = payload.clone();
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
            // предписания обращения идут за тем, кто его ведёт: одно дело — один инспектор
            db::exec(
                db,
                "update prescriptions set inspector = $1 where appeal_id = $2 and status = any($3)",
                &[&inspector, &appeal_id, &ACTIVE_PRESCRIPTION.as_slice()],
            )
            .await?;
        }
        EventType::KnmDone => knm_done(db, appeal_id, payload, &mut stored, today).await?,
        EventType::PrescriptionIssued => {
            due = Some(prescription_issued(db, (appeal_id, house_id), payload, &mut stored, author, today).await?);
        }
        EventType::PrescriptionChecked => {
            prescription_checked(db, appeal_id, payload, &mut stored, today).await?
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
        &[&appeal_id, &house_id, &kind.as_str(), &stored, &author, &today, &due],
    )
    .await?;
    Ok(())
}

fn bad(text: impl Into<String>) -> ApiError {
    ApiError::bad_request(text)
}

/// Дата из `payload`: нет или пусто — `None`; не по форме — ошибка 400 с названием поля.
fn date_field(payload: &Value, key: &str, what: &str) -> ApiResult<Option<chrono::NaiveDate>> {
    if !truthy(payload.get(key)) {
        return Ok(None);
    }
    iso_date(payload.get(key))
        .map(Some)
        .ok_or_else(|| bad(format!("{what}: нужна дата ГГГГ-ММ-ДД, payload.{key}")))
}

/// Да или нет из `payload`; без значения — ошибка 400 с подсказкой.
fn flag_field(payload: &Value, key: &str, hint: &str) -> ApiResult<bool> {
    payload
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad(format!("{hint}: payload.{key} — true или false")))
}

fn put_date(stored: &mut Value, key: &str, date: chrono::NaiveDate) {
    stored[key] = json!(date.format("%Y-%m-%d").to_string());
}

/// Итог контрольного мероприятия: оно должно быть назначено, а день итога — не раньше него и не позже «сегодня».
async fn knm_done(db: &impl GenericClient, appeal_id: i64, payload: &Value, stored: &mut Value, today: chrono::NaiveDate) -> ApiResult<()> {
    flag_field(payload, "violation", "Отметьте, выявлено ли нарушение")?;
    let planned = appeal_tracks(db, appeal_id, today)
        .await?
        .knm_date
        .ok_or_else(|| bad("Итог проверки отмечают по назначенному контрольному мероприятию: сначала назначьте его"))?;
    if planned > today {
        return Err(bad(format!(
            "Проверка назначена на {}: итог можно отметить не раньше этого дня",
            ddmmyyyy(planned)
        )));
    }
    let day = date_field(payload, "date", "Дата проведения")?.unwrap_or(today);
    if day < planned {
        return Err(bad(format!(
            "Итог не может быть раньше даты проверки: она назначена на {}",
            ddmmyyyy(planned)
        )));
    }
    if day > today {
        return Err(bad("Дату проведения нельзя поставить позже сегодняшней"));
    }
    put_date(stored, "date", day);
    Ok(())
}

/// Предписание из обращения: запись в `prescriptions` (не демо) со связью с обращением и домом. Возвращает день проверки
/// исполнения: он становится сроком действия в журнале, и проверка попадает в сроки, календарь и выезды.
async fn prescription_issued(
    db: &impl GenericClient,
    (appeal_id, house_id): (i64, Option<i64>),
    payload: &Value,
    stored: &mut Value,
    author: Option<InspectorId>,
    today: chrono::NaiveDate,
) -> ApiResult<chrono::NaiveDate> {
    let chain = appeal_tracks(db, appeal_id, today).await?.chain;
    if !matches!(chain, ChainStatus::NeedPrescription | ChainStatus::NotFixed) {
        return Err(bad(
            "Предписание выдают после итога проверки «есть нарушение» или «не исполнено»: сначала отметьте итог",
        ));
    }
    let Some(house_id) = house_id.filter(|&h| h != 0) else {
        return Err(bad("Предписание привязывается к дому, а у обращения дома нет: выберите дом в карточке обращения"));
    };
    let requirement = payload.get("requirement").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if requirement.is_empty() {
        return Err(bad("Напишите, что требуется сделать: payload.requirement"));
    }
    let deadline = date_field(payload, "deadline", "Срок исполнения")?
        .ok_or_else(|| bad("Укажите срок исполнения предписания: payload.deadline"))?;
    if deadline <= today {
        return Err(bad("Срок исполнения должен быть позже дня выдачи предписания"));
    }
    let explicit = date_field(payload, "check_date", "День проверки")?;
    if explicit.is_some_and(|check| check < deadline) {
        return Err(bad("Проверку исполнения нельзя назначить раньше срока исполнения"));
    }
    let a = db::one(
        db,
        "select a.assignee, a.problem_code, a.subsubject, h.uk_inn from appeals a left join houses h on h.id = $2 where a.id = $1",
        &[&appeal_id, &house_id],
    )
    .await?;
    let inspector: Option<InspectorId> = author.or(a.try_get("assignee")?);
    let inspector = inspector.ok_or_else(|| bad("Сначала назначьте инспектора обращения: проверка исполнения встаёт в его выезды"))?;
    // проверка исполнения — выезд: не больше трёх в день у инспектора. Не выбрали день — первый свободный не раньше срока
    let check = match explicit {
        Some(check) => {
            lock_visit_day(db, inspector, check).await?;
            validate_capacity(crate::visits::visit_count(db, inspector, check, None).await?)?;
            check
        }
        None => crate::visits::first_free_day(db, inspector, deadline).await?,
    };
    let n: i64 = db::one(db, "select count(*) as n from prescriptions where appeal_id = $1", &[&appeal_id])
        .await?
        .try_get("n")?;
    let id = format!("ПР-{appeal_id}-{}", n + 1);
    let number = payload
        .get("number")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map_or_else(|| id.clone(), str::to_string);
    let violation: Option<String> = a.try_get("subsubject")?;
    let uk_inn: Option<String> = a.try_get("uk_inn")?;
    db::exec(
        db,
        "insert into prescriptions (id, number, house_id, uk_inn, violation_type, requirement, issued_date, deadline_date, check_date,
                                    status, inspector, is_demo, appeal_id)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'действует', $10, false, $11)",
        &[&id, &number, &house_id, &uk_inn, &violation, &requirement, &today, &deadline, &check, &inspector, &appeal_id],
    )
    .await?;
    stored["number"] = json!(number);
    stored["requirement"] = json!(requirement);
    stored["prescription_id"] = json!(id);
    put_date(stored, "deadline", deadline);
    put_date(stored, "check_date", check);
    Ok(check)
}

/// Итог проверки исполнения: действующее предписание обращения закрывается как «исполнено» или «не исполнено».
/// Проверка может быть и досрочной (до срока исполнения), но не раньше выдачи и не позже «сегодня».
async fn prescription_checked(db: &impl GenericClient, appeal_id: i64, payload: &Value, stored: &mut Value, today: chrono::NaiveDate) -> ApiResult<()> {
    let fixed = flag_field(payload, "fixed", "Отметьте, устранено ли нарушение")?;
    let Some(p) = db::opt(
        db,
        "select id, number, issued_date from prescriptions where appeal_id = $1 and status = any($2) order by issued_date desc, id desc limit 1",
        &[&appeal_id, &ACTIVE_PRESCRIPTION.as_slice()],
    )
    .await?
    else {
        return Err(bad("По этому обращению нет действующего предписания: проверять нечего"));
    };
    let (id, issued): (String, chrono::NaiveDate) = (p.try_get("id")?, p.try_get("issued_date")?);
    let day = date_field(payload, "date", "Дата проверки")?.unwrap_or(today);
    // проверка до срока — досрочная: инспектор может приехать раньше, поэтому границы снизу — выдача предписания
    if day < issued {
        return Err(bad(format!(
            "Предписание выдано {}: проверка исполнения не может быть раньше",
            ddmmyyyy(issued)
        )));
    }
    if day > today {
        return Err(bad("Дату проверки нельзя поставить позже сегодняшней"));
    }
    db::exec(
        db,
        "update prescriptions set status = $1 where id = $2",
        &[&if fixed { "исполнено" } else { "не исполнено" }, &id],
    )
    .await?;
    stored["prescription_id"] = json!(id);
    if let Some(number) = p.try_get::<_, Option<String>>("number")? {
        stored["number"] = json!(number);
    }
    put_date(stored, "date", day);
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
