//! `inspector demo`: правдоподобная неделя работы инспекторов для показа — запросы в УК, ответы «устранено» и
//! «не устранено», проверки, ответы заявителям и закрытые обращения. Без неё «Итог недели» и «За вчера и сегодня»
//! на главной пустые: в выгрузке есть обращения, но нет ни одного действия инспектора.
//!
//! Действия пишутся тем же путём, что из интерфейса (`record_event`), с датами прошлой недели и пометкой
//! `"demo": true` в журнале. Повторно не добавляет. Убрать: `inspector-loader load` или `deploy/install.sh --reload`.

use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_dto::{EventType, InspectorId};
use inspector_domain::letters::add_workdays;
use serde_json::{Value, json};

use crate::app::{App, plus_days};
use crate::db;
use crate::error::ApiResult;
use crate::events::{lock_visit_day, record_event};
use crate::recompute::recompute;

/// Запрос пишется только туда, где УК дома известна. Сколько верхних таких обращений специалиста не трогаем: они остаются в плане с кнопкой «Подготовить запрос».
const KEEP_TOP: usize = 3;
/// Сколько обращений специалиста прошли весь путь за неделю: запрос → ответ УК → дальше.
const ANSWERED: usize = 8;

struct Appeal {
    id: i64,
    house_id: Option<i64>,
}

/// Что добавлено: для отчёта в консоль.
#[derive(Default)]
pub struct Done {
    pub inspectors: usize,
    pub events: usize,
    pub closed: usize,
    pub moved_visits: usize,
}

async fn put(
    db: &impl GenericClient,
    app: &App,
    a: &Appeal,
    kind: EventType,
    payload: Value,
    (author, day): (InspectorId, NaiveDate),
    done: &mut Done,
) -> ApiResult<()> {
    let mut payload = payload;
    payload["demo"] = json!(true);
    record_event(db, app, (a.id, a.house_id), kind, &payload, Some(author), day).await?;
    done.events += 1;
    Ok(())
}

/// Исправляет перегруженные дни; сначала переносит демо-предписания, затем остальные выезды.
async fn rebalance_visits(db: &impl GenericClient, app: &App, today: NaiveDate) -> ApiResult<usize> {
    let overloaded = db::rows(db, "select inspector, visit_date, count(*)::bigint as n from (select a.assignee as inspector, s.knm_date as visit_date from appeal_state s join appeals a on a.id = s.appeal_id where a.assignee is not null and s.knm_date is not null union all select p.inspector, p.check_date from prescriptions p where p.inspector is not null and p.check_date is not null and p.status in ('действует', 'срок истёк, проверка не проведена')) v group by inspector, visit_date having count(*) > 3 order by visit_date, inspector", &[]).await?;
    let mut moved = 0;
    for row in overloaded {
        let who: InspectorId = row.try_get("inspector")?;
        let source: NaiveDate = row.try_get("visit_date")?;
        lock_visit_day(db, who, source).await?;
        let count = crate::visits::visit_count(db, who, source, None).await?;
        let candidates = db::rows(db, "select kind, id from (select 0 as priority, 'prescription' as kind, p.id::text as id from prescriptions p where p.inspector = $1 and p.check_date = $2 and p.is_demo and p.status in ('действует', 'срок истёк, проверка не проведена') union all select 1, 'prescription', p.id::text from prescriptions p where p.inspector = $1 and p.check_date = $2 and not p.is_demo and p.status in ('действует', 'срок истёк, проверка не проведена') union all select 2, 'appeal', a.id::text from appeals a join appeal_state s on s.appeal_id = a.id where a.assignee = $1 and s.knm_date = $2) v order by priority, id", &[&who, &source]).await?;
        for candidate in candidates.iter().take(count.saturating_sub(3) as usize) {
            let mut target = add_workdays(source.max(today), 1);
            loop {
                lock_visit_day(db, who, target).await?;
                if crate::visits::visit_count(db, who, target, None).await? < 3 { break; }
                target = add_workdays(target, 1);
            }
            let kind: String = candidate.try_get("kind")?;
            let id: String = candidate.try_get("id")?;
            if kind == "prescription" {
                db::exec(db, "update prescriptions set check_date = $1 where id = $2", &[&target, &id]).await?;
            } else {
                let appeal_id: i64 = id.parse().map_err(|_| crate::error::ApiError::internal("Неверный номер обращения"))?;
                let payload = json!({"date": target, "demo": true, "demo_rebalance": true, "previous_date": source});
                db::exec(db, "insert into events (appeal_id, house_id, type, payload, author, event_date, due_date) select id, house_id, 'knm_planned', $2::jsonb, null, $3, $4 from appeals where id = $1", &[&appeal_id, &payload, &today, &target]).await?;
                recompute(db, app, Some(&[appeal_id]), today).await?;
            }
            moved += 1;
        }
    }
    Ok(moved)
}

pub async fn seed(db: &impl GenericClient, app: &App) -> Result<Done, String> {
    let failed = |e: crate::error::ApiError| e.detail;
    let today = db::today_of(db).await.map_err(failed)?;
    let already: i64 = db::one(db, "select count(*) as n from events where payload->>'demo' = 'true' and payload->>'demo_chain' is null", &[])
        .await
        .map_err(failed)?
        .try_get("n")
        .map_err(|e| e.to_string())?;
    let mut done = Done { moved_visits: rebalance_visits(db, app, today).await.map_err(failed)?, ..Done::default() };
    if already > 0 { return Ok(done); }

    let inspectors: Vec<InspectorId> = db::rows(db, "select distinct assignee from appeals where is_open and assignee is not null order by 1", &[])
        .await
        .map_err(failed)?
        .iter()
        .map(|r| r.try_get("assignee"))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;

    for who in inspectors {
        let appeals: Vec<(Appeal, String)> = db::rows(
            db,
            "select a.id, a.house_id, h.uk_inn from appeals a join appeal_state s on s.appeal_id = a.id
               join houses h on h.id = a.house_id
              where a.is_open and a.assignee = $1 and s.uk_status = 'нет запроса' and s.knm_date is null and h.uk_inn is not null
              order by s.score desc, a.received, a.id",
            &[&who],
        )
        .await
        .map_err(failed)?
        .iter()
        .map(|r| Ok((Appeal { id: r.try_get("id")?, house_id: r.try_get("house_id")? }, r.try_get::<_, String>("uk_inn")?)))
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()
        .map_err(|e| e.to_string())?;
        // самую большую группу на одну УК не трогаем: она остаётся на главной в «Одним письмом»
        let mut per_uk: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for (_, inn) in &appeals {
            *per_uk.entry(inn.as_str()).or_default() += 1;
        }
        let keep = per_uk.iter().filter(|(_, n)| **n >= 2).max_by_key(|(inn, n)| (**n, std::cmp::Reverse(*inn))).map(|(inn, _)| inn.to_string());
        let appeals: Vec<Appeal> = appeals.into_iter().filter(|(_, inn)| Some(inn) != keep.as_ref()).map(|(a, _)| a).collect();
        let rest: Vec<&Appeal> = appeals.iter().skip(KEEP_TOP).collect();
        if rest.is_empty() {
            continue;
        }
        done.inspectors += 1;
        let mut it = rest.into_iter();
        let d = |n: i64| plus_days(today, n);

        // сегодня: один запрос уже отправлен — в плане он зачёркнут
        if let Some(a) = it.next() {
            put(db, app, a, EventType::UkRequestSent, json!({}), (who, today), &mut done).await.map_err(failed)?;
        }
        // неделю назад отправили два запроса, УК не ответила в срок — в плане «Назначить проверку»
        for a in it.by_ref().take(2) {
            put(db, app, a, EventType::UkRequestSent, json!({}), (who, d(-6)), &mut done).await.map_err(failed)?;
        }
        // вчера отправили запрос — ждём ответ
        if let Some(a) = it.next() {
            put(db, app, a, EventType::UkRequestSent, json!({}), (who, d(-1)), &mut done).await.map_err(failed)?;
        }
        // прошли путь за неделю: из восьми УК устранили шесть, по двум назначена проверка
        let path: Vec<&Appeal> = it.take(ANSWERED).collect();
        let last = path.len().saturating_sub(1);
        for (i, a) in path.into_iter().enumerate() {
            let sent = d(-7 + (i % 3) as i64);
            // последний ответ пришёл вчера — он попадёт в «За вчера и сегодня»
            let answered = if i == last { d(-1) } else { plus_days(sent, 2) };
            let fixed = !matches!(i, 2 | 5);
            put(db, app, a, EventType::UkRequestSent, json!({}), (who, sent), &mut done).await.map_err(failed)?;
            put(db, app, a, EventType::UkAnswered, json!({ "fixed": fixed }), (who, answered), &mut done).await.map_err(failed)?;
            let next = plus_days(answered, 1).min(today);
            if !fixed {
                let mut day = add_workdays(today, 1);
                loop {
                    lock_visit_day(db, who, day).await.map_err(failed)?;
                    if crate::visits::visit_count(db, who, day, None).await.map_err(failed)? < 3 { break; }
                    day = add_workdays(day, 1);
                }
                let knm = day.format("%Y-%m-%d").to_string();
                put(db, app, a, EventType::KnmPlanned, json!({ "date": knm }), (who, next), &mut done).await.map_err(failed)?;
                recompute(db, app, Some(&[a.id]), today).await.map_err(failed)?;
            } else if i < 4 {
                put(db, app, a, EventType::CitizenAnswered, json!({ "final": true }), (who, next), &mut done).await.map_err(failed)?;
                put(db, app, a, EventType::Closed, json!({}), (who, next), &mut done).await.map_err(failed)?;
                done.closed += 1;
            }
        }
    }
    recompute(db, app, None, today).await.map_err(failed)?;
    Ok(done)
}

/// Сколько обращений администратора получают демо-действия: ждут ответа, просрочены, ответ получен.
const INBOX_WAITING: usize = 6;
const INBOX_OVERDUE: usize = 4;
const INBOX_ANSWERED: usize = 5;

async fn admin_put(db: &impl GenericClient, app: &App, a: &Appeal, kind: EventType, payload: Value, day: NaiveDate) -> ApiResult<()> {
    let mut payload = payload;
    payload["demo"] = json!(true);
    payload["by"] = json!("demo.manager");
    record_event(db, app, (a.id, a.house_id), kind, &payload, None, day).await
}

/// Для показа «Входящих»: несколько обращений администратора уже в работе — ждут ответа, просрочены, ответ получен.
/// Берётся каждое седьмое обращение этапа «у администратора» по номеру, чтобы колонки не были из одного округа.
/// Остальные остаются новыми. Пишется без автора, как действия администратора, с пометкой `"demo": true`.
pub async fn seed_inbox(db: &impl GenericClient, app: &App) -> Result<usize, String> {
    let failed = |e: crate::error::ApiError| e.detail;
    let today = db::today_of(db).await.map_err(failed)?;
    let rows = db::rows(
        db,
        "select a.id, a.house_id from appeals a join appeal_state s on s.appeal_id = a.id
          where a.is_open and a.stage = 'admin' order by a.id",
        &[],
    )
    .await
    .map_err(failed)?;
    let appeals: Vec<Appeal> = rows
        .iter()
        .step_by(7)
        .take(INBOX_WAITING + INBOX_OVERDUE + INBOX_ANSWERED)
        .map(|r| Ok(Appeal { id: r.try_get("id")?, house_id: r.try_get("house_id")? }))
        .collect::<Result<_, tokio_postgres::Error>>()
        .map_err(|e| e.to_string())?;
    let mut written = 0;
    for (i, a) in appeals.iter().enumerate() {
        let body = json!({ "body": "Запрос направлен (демо)", "to_email": "", "to_name": "" });
        let (sent, answered) = if i < INBOX_WAITING {
            (plus_days(today, -1), None)
        } else if i < INBOX_WAITING + INBOX_OVERDUE {
            (plus_days(today, -8), None)
        } else {
            (plus_days(today, -4), Some(plus_days(today, -1)))
        };
        admin_put(db, app, a, EventType::UkRequestSent, body.clone(), sent).await.map_err(failed)?;
        admin_put(db, app, a, EventType::OmsuRequestSent, body, sent).await.map_err(failed)?;
        written += 2;
        if let Some(day) = answered {
            // фото, акт, фото, и два ответа без доказательств: из них «устранено» закрыть нельзя
            let (from, evidence) = [("uk", "photo"), ("omsu", "act"), ("uk", "photo"), ("uk", "none"), ("omsu", "none")][i - INBOX_WAITING - INBOX_OVERDUE];
            admin_put(db, app, a, EventType::AnswerReceived, json!({ "from": from, "evidence": evidence, "note": "" }), day).await.map_err(failed)?;
            written += 1;
        }
    }
    let ids: Vec<i64> = appeals.iter().map(|a| a.id).collect();
    recompute(db, app, Some(&ids), today).await.map_err(failed)?;
    Ok(written)
}

/// У каких инспекторов готовятся цепочки.
const CHAIN_INSPECTORS: [InspectorId; 2] = [1, 2];

/// Как далеко в цепочке дошло обращение. Дни — смещение от «сегодня».
#[derive(Clone, Copy)]
enum Path {
    /// КНМ: нарушения нет → ответ заявителю → закрыто.
    NoViolation,
    /// КНМ: нарушение → предписание → исполнено → ответ → закрыто.
    Executed,
    /// КНМ: нарушение → предписание → не исполнено → новое предписание (идёт срок).
    NotExecutedThenNew,
    /// КНМ: нарушение → предписание, проверка исполнения завтра.
    PrescriptionActive,
    /// КНМ: нарушение, предписание ещё не выдано.
    AwaitingPrescription,
    /// КНМ: нарушение → предписание → исполнено, заявителю ещё не ответили.
    ExecutedNotAnswered,
    /// КНМ назначена на прошлый день, итог не отмечен: на показе — «Отметить итог».
    KnmWithoutResult { held_days_ago: i64 },
    /// Предписание, срок которого наступил, проверка исполнения назначена заранее: на показе — «Проверить исполнение».
    PrescriptionDue { deadline_days_ago: i64, check_today: bool },
}

/// Что получилось: для отчёта в консоль.
#[derive(Default)]
pub struct Chains {
    pub appeals: usize,
    pub events: usize,
}

fn day_text(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

/// Пройденные цепочки второй половины процесса на обращениях Инспектора 1 и Инспектора 2: чтобы на показе было что
/// открыть и нажать «сегодня». Правила выездов не ослабляются: КНМ назначается не раньше следующего дня после дня
/// назначения, проверки исполнения встают на свободные дни (не больше трёх выездов в день у инспектора).
///
/// - **Не дошло до итога:** КНМ назначена на прошлые дни (у Инспектора 1 — 16.11, у Инспектора 2 — 13.11), итог не
///   отмечен; предписание, срок которого наступил, с проверкой исполнения на прошлый день или сегодня, назначенной заранее.
/// - **Пройдено:** нет нарушения; предписание исполнено; не исполнено → новое; предписание действует; нарушение выявлено,
///   предписания ещё нет; исполнено, заявителю ещё не ответили.
///
/// Берутся самые старые открытые обращения инспектора с домом и без единого действия (запускать до [`seed`], пока такие
/// есть); до передачи они проходят «Входящие» администратора (запросы в УК и администрацию, ответ «не устранено»).
/// Цепочки укладываются в последние десять дней (обращение старше). Пишется тем же путём, что из интерфейса
/// (`record_event`), с пометкой `"demo": true` и `"demo_chain": true`. Повторно ничего не добавляет.
pub async fn seed_chains(db: &impl GenericClient, app: &App) -> Result<Chains, String> {
    let failed = |e: crate::error::ApiError| e.detail;
    let sql_err = |e: tokio_postgres::Error| e.to_string();
    let already: i64 = db::one(db, "select count(*) as n from events where payload->>'demo_chain' = 'true'", &[])
        .await
        .map_err(failed)?
        .try_get("n")
        .map_err(sql_err)?;
    let mut done = Chains::default();
    if already > 0 {
        return Ok(done);
    }
    let today = db::today_of(db).await.map_err(failed)?;
    let mut ids = Vec::new();
    for who in CHAIN_INSPECTORS {
        let paths = [
            Path::NoViolation,
            Path::Executed,
            Path::NotExecutedThenNew,
            if who == 1 { Path::PrescriptionActive } else { Path::AwaitingPrescription },
            Path::ExecutedNotAnswered,
            Path::KnmWithoutResult { held_days_ago: if who == 1 { 1 } else { 4 } },
            Path::PrescriptionDue { deadline_days_ago: if who == 1 { 2 } else { 3 }, check_today: who == 1 },
        ];
        // самая длинная цепочка занимает 10 дней после поступления
        let pool = db::rows(
            db,
            "select a.id, a.house_id from appeals a
              where a.is_open and a.assignee = $1 and a.house_id is not null and a.received <= $2::date - 11
                and not exists (select 1 from events e where e.appeal_id = a.id and e.type <> 'assigned')
              order by a.received, a.id limit $3",
            &[&who, &today, &(paths.len() as i64)],
        )
        .await
        .map_err(failed)?;
        for (r, path) in pool.iter().zip(paths) {
            let a = Appeal { id: r.try_get("id").map_err(sql_err)?, house_id: r.try_get("house_id").map_err(sql_err)? };
            // все цепочки укладываются в последние десять дней: s(n) — n-й день от начала (поступление раньше него),
            // t(n) — n дней от «сегодня»; так итоги попадают и в «неделю» кабинета администратора
            let s = |n: i64| plus_days(today, n - 10);
            let t = |n: i64| plus_days(today, n);
            ids.push(a.id);
            done.appeals += 1;
            let (a_id, a_house) = (a.id, a.house_id);
            let mut put = |kind: EventType, mut payload: Value, by: Option<InspectorId>, day: NaiveDate| {
                payload["demo"] = json!(true);
                payload["demo_chain"] = json!(true);
                done.events += 1;
                async move { record_event(db, app, (a_id, a_house), kind, &payload, by, day).await }
            };
            let admin = |mut payload: Value| {
                payload["by"] = json!("demo.manager");
                payload
            };
            // администратор: запросы в УК и администрацию, ответ «не устранено», передача инспектору
            let sent = json!({ "body": "Запрос направлен (демо)", "to_email": "", "to_name": "" });
            put(EventType::UkRequestSent, admin(sent.clone()), None, s(0)).await.map_err(failed)?;
            put(EventType::OmsuRequestSent, admin(sent), None, s(0)).await.map_err(failed)?;
            put(EventType::AnswerReceived, admin(json!({ "from": "uk", "evidence": "photo", "note": "" })), None, s(2)).await.map_err(failed)?;
            put(EventType::UkAnswered, admin(json!({ "fixed": false })), None, s(3)).await.map_err(failed)?;
            put(EventType::HandedOver, admin(json!({ "inspector": who, "reason": "not_fixed" })), None, s(3)).await.map_err(failed)?;

            let by = Some(who);
            // проверка проводится не раньше следующего дня после назначения; «ждёт предписания» — вчера
            let (planned, held) = match path {
                Path::AwaitingPrescription => (t(-3), t(-1)),
                Path::KnmWithoutResult { held_days_ago } => (s(3), t(-held_days_ago)),
                _ => (s(3), s(5)),
            };
            put(EventType::KnmPlanned, json!({ "date": day_text(held) }), by, planned).await.map_err(failed)?;
            if matches!(path, Path::KnmWithoutResult { .. }) {
                continue;
            }
            let violation = !matches!(path, Path::NoViolation);
            let note = if violation { "Составлен акт проверки" } else { "Акт проверки: замечаний нет" };
            put(EventType::KnmDone, json!({ "violation": violation, "date": day_text(held), "note": note }), by, held).await.map_err(failed)?;
            let requirement = "Устранить выявленное нарушение и представить подтверждающие документы";
            // день проверки исполнения не указываем: сервер сам ставит первый свободный не раньше срока (до трёх выездов в день)
            let issue = |deadline: NaiveDate| json!({ "requirement": requirement, "deadline": day_text(deadline) });
            let answer = |kind: &str, last: bool| json!({ "final": last, "kind": kind, "body": "Ответ заявителю (демо)" });
            match path {
                Path::NoViolation => {
                    put(EventType::CitizenAnswered, answer("knm_no_violation", true), by, s(6)).await.map_err(failed)?;
                    put(EventType::Closed, json!({ "result": "Нарушение не подтвердилось" }), by, s(6)).await.map_err(failed)?;
                }
                Path::Executed | Path::ExecutedNotAnswered => {
                    put(EventType::PrescriptionIssued, issue(s(8)), by, held).await.map_err(failed)?;
                    put(EventType::PrescriptionChecked, json!({ "fixed": true, "date": day_text(s(8)) }), by, s(8)).await.map_err(failed)?;
                    if matches!(path, Path::Executed) {
                        put(EventType::CitizenAnswered, answer("prescription_done", true), by, s(9)).await.map_err(failed)?;
                        put(EventType::Closed, json!({ "result": "Нарушение устранено после проверки" }), by, s(9)).await.map_err(failed)?;
                    }
                }
                Path::NotExecutedThenNew => {
                    put(EventType::PrescriptionIssued, issue(s(8)), by, held).await.map_err(failed)?;
                    put(EventType::PrescriptionChecked, json!({ "fixed": false, "date": day_text(s(8)), "note": "Работы не начаты" }), by, s(8)).await.map_err(failed)?;
                    put(EventType::PrescriptionIssued, issue(t(4)), by, s(8)).await.map_err(failed)?;
                    put(EventType::CitizenAnswered, answer("prescription_not_done", false), by, s(8)).await.map_err(failed)?;
                }
                Path::PrescriptionActive => {
                    put(EventType::PrescriptionIssued, issue(t(1)), by, held).await.map_err(failed)?;
                    put(EventType::CitizenAnswered, answer("prescription_issued", false), by, s(6)).await.map_err(failed)?;
                }
                Path::PrescriptionDue { deadline_days_ago, check_today } => {
                    // срок вышел, проверка исполнения назначена заранее: на сегодня или на день срока
                    let mut payload = issue(t(-deadline_days_ago));
                    if check_today {
                        payload["check_date"] = json!(day_text(today));
                    }
                    put(EventType::PrescriptionIssued, payload, by, held).await.map_err(failed)?;
                    put(EventType::CitizenAnswered, answer("prescription_issued", false), by, plus_days(held, 1)).await.map_err(failed)?;
                }
                Path::AwaitingPrescription | Path::KnmWithoutResult { .. } => {}
            }
        }
    }
    recompute(db, app, Some(&ids), today).await.map_err(failed)?;
    Ok(done)
}
