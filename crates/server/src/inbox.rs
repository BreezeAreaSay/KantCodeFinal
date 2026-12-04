//! «Входящие» администратора: обращения этапа «у администратора» по колонкам и его действия.
//!
//! Этап и колонка берутся из журнала (`inspector_domain::inbox`): запрос в УК и в администрацию (срок три рабочих дня),
//! ответ с доказательствами, затем закрытие «устранено» или передача инспектору. Всё пишется в тот же журнал
//! обращения, что действия инспектора, но без автора: у администратора нет номера в справочнике инспекторов,
//! поэтому логин кладётся в `payload.by`.

use std::collections::HashMap;
use std::path::Path as FsPath;

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::districts::{self, DISTRICTS};
use inspector_domain::inbox::{self, Entry, Evidence, Journal, Phase};
use inspector_domain::text::short;
use inspector_domain::workload;
use inspector_dto::{
    Account, EventType, EvidenceKind, HandoverCandidate, HandoverOptions, InboxAnswer, InboxAnswerBody,
    InboxCitizenDraft, InboxCloseBody, InboxCounts, InboxDistrict, InboxHandoverBody, InboxItem, InboxParty,
    InboxPhase, InboxRecipients, InboxRequest, InboxResponse, InboxSentBody, InspectorId, Severity, UkRef,
};
use serde_json::{Value, json};
use tokio_postgres::Row;

use crate::app::{App, AppState};
use crate::appeal::appeal_detail;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::events::record_event;
use crate::letters::letter_address;
use crate::params::{Query, path_int};
use crate::recompute::recompute;
use crate::territory::{self, LOCATE_COLUMNS, row_district};

/// Записи журнала, из которых складывается колонка.
const JOURNAL_EVENTS: [&str; 4] = ["uk_request_sent", "omsu_request_sent", "answer_received", "reopened"];

/// Сколько обращений в колонке отдаём по умолчанию и не больше скольких.
const LIMIT_DEFAULT: i64 = 40;
const LIMIT_MAX: i64 = 500;

fn phase_dto(phase: Phase) -> InboxPhase {
    match phase {
        Phase::New => InboxPhase::New,
        Phase::Waiting => InboxPhase::Waiting,
        Phase::Answered => InboxPhase::Answered,
        Phase::Overdue => InboxPhase::Overdue,
    }
}

fn evidence_dto(evidence: Evidence) -> EvidenceKind {
    match evidence {
        Evidence::Photo => EvidenceKind::Photo,
        Evidence::Act => EvidenceKind::Act,
        Evidence::None => EvidenceKind::None,
    }
}

/// Название округа для показа.
fn district_name(code: &str) -> Option<String> {
    districts::index_of(code).map(districts::short_name)
}

/// Журнал каждого обращения этапа «у администратора» (или одного обращения `only`).
async fn journals(db: &impl GenericClient, only: Option<i64>) -> ApiResult<HashMap<i64, Journal>> {
    let kinds: Vec<&str> = JOURNAL_EVENTS.to_vec();
    let rows = db::rows(
        db,
        "select e.appeal_id, e.type, e.event_date, e.due_date, coalesce(e.payload->>'from', '') as party,
                coalesce(e.payload->>'evidence', '') as evidence, coalesce(e.payload->>'note', '') as note
           from events e join appeals a on a.id = e.appeal_id
          where a.is_open and a.stage = 'admin' and e.type = any($1) and ($2::bigint is null or a.id = $2)
          order by e.id",
        &[&kinds, &only],
    )
    .await?;
    let mut all: HashMap<i64, Journal> = HashMap::new();
    for r in &rows {
        let kind: String = r.try_get("type")?;
        let (party, evidence, note): (String, String, String) = (r.try_get("party")?, r.try_get("evidence")?, r.try_get("note")?);
        all.entry(r.try_get("appeal_id")?).or_default().push(&Entry {
            kind: &kind,
            date: r.try_get("event_date")?,
            due: r.try_get("due_date")?,
            from: &party,
            evidence: &evidence,
            note: &note,
        });
    }
    Ok(all)
}

fn item_of_row(r: &Row, app: &App, journal: &Journal, today: NaiveDate) -> ApiResult<InboxItem> {
    let received: NaiveDate = r.try_get("received")?;
    let uk = match (r.try_get::<_, Option<String>>("uk_inn")?, r.try_get::<_, Option<String>>("uk_name")?) {
        (Some(inn), Some(name)) if !inn.is_empty() => Some(UkRef { inn, name }),
        _ => None,
    };
    let district = row_district(r)?;
    let (code, topic): (Option<String>, Option<String>) = (r.try_get("problem_code")?, r.try_get("subsubject")?);
    let request = |s: &Option<inbox::Sent>| s.map(|s| InboxRequest { sent: s.date, due: s.due });
    Ok(InboxItem {
        id: r.try_get("id")?,
        phase: phase_dto(journal.phase(today)),
        received,
        reply_due: app.reply_due(received),
        days_left: r.try_get("days_left")?,
        severity: Severity(u8::try_from(r.try_get::<_, i32>("severity")?.clamp(0, 3)).unwrap_or(0)),
        problem: app.problem_label(code.as_deref(), topic.as_deref()),
        text: short(&r.try_get::<_, String>("description")?, 200),
        address: r.try_get("address")?,
        district: district.map(str::to_string),
        district_name: district.and_then(district_name),
        uk,
        uk_request: request(&journal.uk),
        omsu_request: request(&journal.omsu),
        wait_due: journal.wait_due().filter(|_| journal.answer.is_none()),
        wait_days: journal.wait_due().filter(|_| journal.answer.is_none()).map(|due| inbox::workdays_between(today, due)),
        answer: journal.answer.as_ref().map(|a| InboxAnswer {
            date: a.date,
            from: if a.from == "omsu" { InboxParty::Omsu } else { InboxParty::Uk },
            evidence: evidence_dto(a.evidence),
            note: a.note.clone(),
        }),
    })
}

const ITEMS_SQL: &str = "
select a.id, a.received, a.subsubject, a.problem_code, a.address, left(a.description, 400) as description,
       h.uk_inn, c.name as uk_name, s.severity, s.days_left, {LOCATE}
  from appeals a join appeal_state s on s.appeal_id = a.id
  left join houses h on h.id = a.house_id left join companies c on c.inn = h.uk_inn
 where a.is_open and a.stage = 'admin' and ($1::bigint is null or a.id = $1)";

/// Все обращения этапа «у администратора» (или одно) с колонкой на `today`.
async fn items(db: &impl GenericClient, app: &App, today: NaiveDate, only: Option<i64>) -> ApiResult<Vec<InboxItem>> {
    let rows = db::rows(db, &ITEMS_SQL.replace("{LOCATE}", LOCATE_COLUMNS), &[&only]).await?;
    let journals = journals(db, only).await?;
    let empty = Journal::default();
    rows.iter()
        .map(|r| {
            let id: i64 = r.try_get("id")?;
            item_of_row(r, app, journals.get(&id).unwrap_or(&empty), today)
        })
        .collect()
}

/// Обращение этапа «у администратора»; иначе ошибка: действие во «Входящих» только по ним.
async fn admin_item(db: &impl GenericClient, app: &App, id: i64, today: NaiveDate) -> ApiResult<(InboxItem, Journal)> {
    let found = db::opt(db, "select is_open, stage from appeals where id = $1", &[&id]).await?;
    let Some(found) = found else { return Err(ApiError::not_found("Обращение не найдено")) };
    let stage: String = found.try_get("stage")?;
    if !found.try_get::<_, bool>("is_open")? || stage != "admin" {
        return Err(ApiError::bad_request("Обращение уже не у администратора: оно закрыто или передано инспектору"));
    }
    let item = items(db, app, today, Some(id)).await?.pop().ok_or_else(|| ApiError::not_found("Обращение не найдено"))?;
    let journal = journals(db, Some(id)).await?.remove(&id).unwrap_or_default();
    Ok((item, journal))
}

/// `GET /api/inbox`: колонки «Входящих». Параметры: `district` (код округа или `none`), `order` (`asc` — раньше срок
/// ответа заявителю сверху, по умолчанию; `desc` — наоборот), `limit` — обращений в колонке.
pub async fn inbox(State(app): State<AppState>, q: Query) -> ApiResult<Json<InboxResponse>> {
    let district = q.text("district").filter(|d| !d.is_empty()).map(str::to_string);
    let newest_first = match q.text("order") {
        None | Some("asc") => false,
        Some("desc") => true,
        Some(_) => return Err(ApiError::bad_request("order: нужно asc или desc")),
    };
    let limit = q.int_within("limit", LIMIT_DEFAULT, Some(1), Some(LIMIT_MAX))? as usize;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let all = items(&db, &app, today, None).await?;

    let mut per_district: HashMap<&str, i64> = HashMap::new();
    let mut unknown = 0;
    for item in &all {
        match item.district.as_deref() {
            Some(code) => *per_district.entry(code).or_default() += 1,
            None => unknown += 1,
        }
    }
    let mut list: Vec<InboxDistrict> = DISTRICTS
        .iter()
        .enumerate()
        .map(|(i, (code, ..))| InboxDistrict {
            code: (*code).to_string(),
            name: districts::short_name(i),
            count: per_district.get(code).copied().unwrap_or(0),
        })
        .collect();
    if unknown > 0 {
        list.push(InboxDistrict { code: "none".into(), name: "Округ не определён".into(), count: unknown });
    }

    let mut shown: Vec<InboxItem> = all
        .into_iter()
        .filter(|i| match district.as_deref() {
            None => true,
            Some("none") => i.district.is_none(),
            Some(code) => i.district.as_deref() == Some(code),
        })
        .collect();
    shown.sort_by_key(|i| (i.reply_due, i.id));
    if newest_first {
        shown.reverse();
    }
    let mut counts = InboxCounts::default();
    let mut taken: HashMap<InboxPhase, usize> = HashMap::new();
    let mut out = Vec::new();
    for item in shown {
        match item.phase {
            InboxPhase::New => counts.new += 1,
            InboxPhase::Waiting => counts.waiting += 1,
            InboxPhase::Answered => counts.answered += 1,
            InboxPhase::Overdue => counts.overdue += 1,
        }
        let n = taken.entry(item.phase).or_default();
        if *n < limit {
            *n += 1;
            out.push(item);
        }
    }
    Ok(Json(InboxResponse { today, districts: list, counts, items: out }))
}

/// Справочник администраций муниципалитетов `config/omsu.json`: код округа → название и почта. Файла может не быть,
/// почта может быть пустой: тогда её вписывает администратор в окне письма.
fn administration(root: &FsPath, code: &str) -> (Option<String>, String) {
    let file: Option<Value> = std::fs::read_to_string(root.join("config").join("omsu.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    let entry = file.as_ref().and_then(|f| f.get(code));
    let text = |key: &str| entry.and_then(|e| e.get(key)).and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    (text("name").or_else(|| inbox::administration_name(code)), text("email").unwrap_or_default())
}

/// Округ обращения (код) по дому и адресу.
async fn district_of(db: &impl GenericClient, id: i64) -> ApiResult<Option<&'static str>> {
    let row = db::opt(
        db,
        &format!("select {LOCATE_COLUMNS} from appeals a left join houses h on h.id = a.house_id where a.id = $1"),
        &[&id],
    )
    .await?;
    match row {
        Some(row) => row_district(&row),
        None => Err(ApiError::not_found("Обращение не найдено")),
    }
}

/// `GET /api/inbox/{id}/recipients`: кому пишем и почта из справочников.
pub async fn recipients(State(app): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<InboxRecipients>> {
    let id = path_int(&id, "Номер обращения")?;
    let db = app.pool.get().await?;
    let detail = appeal_detail(&db, &app, id).await?;
    let uk = detail.house.as_ref().and_then(|h| h.uk.as_ref());
    let (omsu_name, omsu_email) = match district_of(&db, id).await? {
        Some(code) => administration(&app.settings.root, code),
        None => (None, String::new()),
    };
    Ok(Json(InboxRecipients {
        uk_name: uk.map(|u| u.name.clone()),
        uk_email: uk.and_then(|u| u.email.clone()).unwrap_or_default(),
        omsu_name,
        omsu_email,
    }))
}

/// Кто это сделал: логин администратора идёт в `payload.by`.
fn with_by(mut payload: Value, account: &Account) -> Value {
    payload["by"] = json!(account.login);
    payload
}

/// `POST /api/inbox/{id}/sent`: запрос в УК или в администрацию отмечен отправленным.
pub async fn sent(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<Account>,
    Path(id): Path<String>,
    Json(body): Json<InboxSentBody>,
) -> ApiResult<Json<InboxItem>> {
    let id = path_int(&id, "Номер обращения")?;
    if body.body.trim().is_empty() {
        return Err(ApiError::bad_request("Письмо пустое"));
    }
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    admin_item(&tx, &app, id, today).await?;
    let house = db::one(&tx, "select house_id from appeals where id = $1", &[&id]).await?.try_get("house_id")?;
    let kind = match body.to {
        InboxParty::Uk => EventType::UkRequestSent,
        InboxParty::Omsu => EventType::OmsuRequestSent,
    };
    let payload = with_by(
        json!({ "body": body.body.trim(), "to_email": body.to_email.trim(), "to_name": body.to_name.trim() }),
        &account,
    );
    record_event(&tx, &app, (id, house), kind, &payload, None, today).await?;
    recompute(&tx, &app, Some(&[id]), today).await?;
    let (item, _) = admin_item(&tx, &app, id, today).await?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `POST /api/inbox/{id}/answer`: ответ получен, отмечены доказательства.
pub async fn answer(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<Account>,
    Path(id): Path<String>,
    Json(body): Json<InboxAnswerBody>,
) -> ApiResult<Json<InboxItem>> {
    let id = path_int(&id, "Номер обращения")?;
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let (_, journal) = admin_item(&tx, &app, id, today).await?;
    if !journal.requested() {
        return Err(ApiError::bad_request("Сначала отметьте, что запрос отправлен"));
    }
    let house = db::one(&tx, "select house_id from appeals where id = $1", &[&id]).await?.try_get("house_id")?;
    let payload = with_by(json!({ "from": body.from.as_str(), "evidence": body.evidence.as_str(), "note": body.note.trim() }), &account);
    record_event(&tx, &app, (id, house), EventType::AnswerReceived, &payload, None, today).await?;
    recompute(&tx, &app, Some(&[id]), today).await?;
    let (item, _) = admin_item(&tx, &app, id, today).await?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `GET /api/inbox/{id}/citizen-draft`: шаблон ответа заявителю при «устранено».
pub async fn citizen_draft(State(app): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<InboxCitizenDraft>> {
    let id = path_int(&id, "Номер обращения")?;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let (_, journal) = admin_item(&db, &app, id, today).await?;
    let detail = appeal_detail(&db, &app, id).await?;
    let uk_name = detail.house.as_ref().and_then(|h| h.uk.as_ref()).map(|u| u.name.as_str()).unwrap_or("");
    let answer = journal.answer.as_ref();
    Ok(Json(InboxCitizenDraft {
        body: inbox::fixed_answer(
            letter_address(&detail),
            uk_name,
            answer.map_or(Evidence::None, |a| a.evidence),
            answer.map(|a| a.date),
        ),
    }))
}

/// `POST /api/inbox/{id}/close`: «устранено» — ответ заявителю и закрытие. Без доказательств нельзя.
pub async fn close(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<Account>,
    Path(id): Path<String>,
    Json(body): Json<InboxCloseBody>,
) -> ApiResult<Json<Value>> {
    let id = path_int(&id, "Номер обращения")?;
    if body.body.trim().is_empty() {
        return Err(ApiError::bad_request("Ответ заявителю пустой"));
    }
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let (_, journal) = admin_item(&tx, &app, id, today).await?;
    let Some(answer) = journal.answer else {
        return Err(ApiError::bad_request("Ответ на запрос ещё не получен"));
    };
    if !answer.evidence.allows_closing() {
        return Err(ApiError::bad_request(
            "Без доказательств (фото или акта) закрыть обращение как «устранено» нельзя: передайте его инспектору",
        ));
    }
    let house = db::one(&tx, "select house_id from appeals where id = $1", &[&id]).await?.try_get("house_id")?;
    let fixed = with_by(
        json!({ "fixed": true, "from": answer.from, "evidence": answer.evidence.as_str(), "note": answer.note }),
        &account,
    );
    record_event(&tx, &app, (id, house), EventType::UkAnswered, &fixed, None, today).await?;
    let reply = with_by(json!({ "final": true, "kind": "problem_fixed", "body": body.body.trim() }), &account);
    record_event(&tx, &app, (id, house), EventType::CitizenAnswered, &reply, None, today).await?;
    record_event(&tx, &app, (id, house), EventType::Closed, &with_by(json!({ "result": "Устранено" }), &account), None, today).await?;
    recompute(&tx, &app, Some(&[id]), today).await?;
    tx.commit().await?;
    Ok(Json(json!({ "closed": true })))
}

/// Кому можно передать обращение этого округа: закреплённые за округом (иначе все), по возрастанию нагрузки.
/// Нагрузка — открытые обращения, уже переданные инспектору.
async fn candidates(db: &impl GenericClient, district: Option<&str>) -> ApiResult<(Vec<HandoverCandidate>, bool)> {
    let rows = db::rows(
        db,
        "select i.id, i.name, count(a.id) filter (where a.is_open and a.stage = 'inspector') as open
           from inspectors i left join appeals a on a.assignee = i.id group by i.id, i.name order by i.id",
        &[],
    )
    .await?;
    let mut all: Vec<HandoverCandidate> = rows
        .iter()
        .map(|r| Ok(HandoverCandidate { id: r.try_get("id")?, name: r.try_get("name")?, open: r.try_get("open")? }))
        .collect::<ApiResult<_>>()?;
    let pools = territory::load_pools(db).await?;
    let pool = territory::pool(&pools, district);
    let fallback = !all.iter().any(|c| pool.contains(&c.id));
    if !fallback {
        all.retain(|c| pool.contains(&c.id));
    }
    all.sort_by_key(|c| (c.open, c.id));
    Ok((all, fallback))
}

/// `GET /api/inbox/{id}/handover`: кому можно передать и кто предложен по умолчанию.
pub async fn handover_options(State(app): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<HandoverOptions>> {
    let id = path_int(&id, "Номер обращения")?;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    admin_item(&db, &app, id, today).await?;
    let district = district_of(&db, id).await?;
    let (inspectors, fallback) = candidates(&db, district).await?;
    let open: Vec<(InspectorId, i64)> = inspectors.iter().map(|c| (c.id, c.open)).collect();
    let ids: Vec<InspectorId> = inspectors.iter().map(|c| c.id).collect();
    Ok(Json(HandoverOptions {
        district_name: district.and_then(district_name),
        default: workload::least_loaded(&ids, &open),
        inspectors,
        fallback,
    }))
}

/// `POST /api/inbox/{id}/handover`: передать инспектору — после ответа «не устранено» или когда срок ответа вышел.
pub async fn handover(
    State(app): State<AppState>,
    axum::Extension(account): axum::Extension<Account>,
    Path(id): Path<String>,
    Json(body): Json<InboxHandoverBody>,
) -> ApiResult<Json<Value>> {
    let id = path_int(&id, "Номер обращения")?;
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let (item, journal) = admin_item(&tx, &app, id, today).await?;
    let reason = match item.phase {
        InboxPhase::Answered => "not_fixed",
        InboxPhase::Overdue => "no_answer",
        InboxPhase::New | InboxPhase::Waiting => {
            return Err(ApiError::bad_request(
                "Передать инспектору можно, когда ответ получен или срок ответа вышел",
            ));
        }
    };
    let district = district_of(&tx, id).await?;
    let (list, _) = candidates(&tx, district).await?;
    let open: Vec<(InspectorId, i64)> = list.iter().map(|c| (c.id, c.open)).collect();
    let ids: Vec<InspectorId> = list.iter().map(|c| c.id).collect();
    let chosen = match body.inspector {
        Some(who) if ids.contains(&who) => who,
        Some(_) => return Err(ApiError::bad_request("Этот инспектор не закреплён за округом обращения")),
        None => workload::least_loaded(&ids, &open).ok_or_else(|| ApiError::bad_request("Нет инспектора, которому можно передать"))?,
    };
    let house = db::one(&tx, "select house_id from appeals where id = $1", &[&id]).await?.try_get("house_id")?;
    // ответ получен, но нарушение не устранено: инспектор видит это в статусе УК и дальше назначает проверку
    if let Some(answer) = &journal.answer {
        let payload = with_by(
            json!({ "fixed": false, "from": answer.from, "evidence": answer.evidence.as_str(), "note": answer.note }),
            &account,
        );
        record_event(&tx, &app, (id, house), EventType::UkAnswered, &payload, None, today).await?;
    }
    let payload = with_by(
        json!({ "inspector": chosen, "reason": reason, "district": district, "note": body.note.trim() }),
        &account,
    );
    record_event(&tx, &app, (id, house), EventType::HandedOver, &payload, None, today).await?;
    recompute(&tx, &app, Some(&[id]), today).await?;
    tx.commit().await?;
    Ok(Json(json!({ "inspector": chosen })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omsu_directory_names_every_district() {
        let root = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (code, ..) in DISTRICTS {
            let (name, _) = administration(&root, code);
            assert!(name.is_some_and(|n| n.starts_with("Администрация")), "нет названия для {code}");
        }
        // без файла название берётся по правилу
        let (name, email) = administration(FsPath::new("/nonexistent"), "27507");
        assert_eq!((name.as_deref(), email.as_str()), (Some("Администрация Гурьевского округа"), ""));
    }
}
