//! Пересчёт состояния обращений: балл, причины, статусы двух дорожек (заявитель и УК).
//!
//! Вызывается после каждого действия инспектора (для одного обращения) и при смене «сегодня» (для всех открытых):
//! «осталось дней» меняется каждый день, даже если ничего не происходило.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::priority::{Prescription, ScoreContext, score};
use inspector_domain::text::strip;
use serde_json::Value;

use crate::app::{ACTIVE_PRESCRIPTION, App};
use crate::db;
use crate::error::ApiResult;

/// Истинно ли значение из JSON в понимании Python: `null`, `false`, ноль и пустое — нет.
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Дата из действия «назначена проверка»: `ГГГГ-ММ-ДД` или `ГГГГММДД`.
pub fn iso_date(value: Option<&Value>) -> Option<NaiveDate> {
    let s = value?.as_str()?;
    if !s.is_ascii() {
        return None;
    }
    let (y, m, d) = match s.len() {
        10 if &s[4..5] == "-" && &s[7..8] == "-" => (&s[..4], &s[5..7], &s[8..]),
        8 => (&s[..4], &s[4..6], &s[6..]),
        _ => return None,
    };
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !(all_digits(y) && all_digits(m) && all_digits(d)) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        y.parse().ok().filter(|&y| y >= 1)?,
        m.parse().ok()?,
        d.parse().ok()?,
    )
}

/// Поправка к баллу из действия инспектора: число или строка с числом, как `int()` в Python.
fn manual_delta(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => strip(s).replace('_', "").parse().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

struct Event {
    kind: String,
    payload: Value,
    due_date: Option<NaiveDate>,
}

/// Статусы обращения: то, что получается из журнала действий.
struct Tracks {
    uk_status: &'static str,
    uk_due: Option<NaiveDate>,
    citizen_status: &'static str,
    knm_date: Option<NaiveDate>,
    manual: i64,
}

fn tracks(events: &[Event], today: NaiveDate) -> Tracks {
    let mut t = Tracks {
        uk_status: "нет запроса",
        uk_due: None,
        citizen_status: "нет ответа",
        knm_date: None,
        manual: 0,
    };
    for e in events {
        let p = &e.payload;
        match e.kind.as_str() {
            "uk_request_sent" => (t.uk_status, t.uk_due) = ("ждём ответ", e.due_date),
            // письмо не отменяет запрос, по которому уже ждут ответ или получили его
            "uk_letter_sent" if t.uk_status == "нет запроса" => {
                t.uk_status = "письмо направлено"
            }
            "uk_answered" => {
                t.uk_status = if truthy(p.get("fixed")) {
                    "устранено"
                } else {
                    "не устранено"
                };
                t.uk_due = None;
            }
            "citizen_answered" => {
                t.citizen_status = if truthy(p.get("final")) {
                    "итоговый ответ"
                } else {
                    "промежуточный ответ"
                };
            }
            "knm_planned" => t.knm_date = iso_date(p.get("date")),
            "priority_adjusted" => t.manual += manual_delta(p.get("delta")),
            _ => {}
        }
    }
    if t.uk_status == "ждём ответ" && t.uk_due.is_some_and(|due| due < today) {
        t.uk_status = "ответа нет, срок вышел";
    }
    t
}

/// Действующее предписание дома: вид нарушения и срок.
type HousePrescription = (Option<String>, Option<NaiveDate>);

/// Пересчитывает состояние обращений `appeal_ids`, а без них — всех открытых. Возвращает, сколько пересчитано.
pub async fn recompute(
    db: &impl GenericClient,
    app: &App,
    appeal_ids: Option<&[i64]>,
    today: NaiveDate,
) -> ApiResult<i64> {
    const APPEALS: &str = "select a.id, a.received, a.subsubject, a.problem_code, a.house_id, a.applicant, a.stage, c.rating_score
        from appeals a left join houses h on h.id = a.house_id left join companies c on c.inn = h.uk_inn
        where ";
    let rows = match appeal_ids {
        Some(ids) => db::rows(db, &format!("{APPEALS}a.id = any($1)"), &[&ids]).await?,
        None => db::rows(db, &format!("{APPEALS}a.is_open"), &[]).await?,
    };
    if rows.is_empty() {
        return Ok(0);
    }
    let mut ids: Vec<i64> = Vec::with_capacity(rows.len());
    let mut house_ids: Vec<i64> = Vec::new();
    for r in &rows {
        ids.push(r.try_get("id")?);
        if let Some(house_id) = r.try_get::<_, Option<i64>>("house_id")?.filter(|&h| h != 0) {
            house_ids.push(house_id);
        }
    }
    house_ids.sort_unstable();
    house_ids.dedup();

    let mut others: HashMap<i64, i64> = HashMap::new();
    for r in db::rows(
        db,
        "select a.id, count(distinct o.applicant) filter (where o.applicant is distinct from a.applicant) as n
           from appeals a join appeals o on o.house_id = a.house_id and o.received between $1::date - 90 and $2::date
           where a.id = any($3) group by a.id",
        &[&today, &today, &ids],
    )
    .await?
    {
        others.insert(r.try_get("id")?, r.try_get("n")?);
    }
    let mut repeat: HashSet<i64> = HashSet::new();
    for r in db::rows(
        db,
        "select a.id from appeals a where a.id = any($1) and a.applicant is not null and exists (
               select 1 from appeals o where o.house_id = a.house_id and o.applicant = a.applicant
                 and o.id <> a.id and o.received <= a.received)",
        &[&ids],
    )
    .await?
    {
        repeat.insert(r.try_get("id")?);
    }
    // предписания дома от ближайшего срока: (вид нарушения, срок)
    let mut prescriptions: HashMap<i64, Vec<HousePrescription>> = HashMap::new();
    for r in db::rows(
        db,
        "select house_id, violation_type, deadline_date from prescriptions where house_id = any($1) and status = any($2) order by deadline_date",
        &[&house_ids, &ACTIVE_PRESCRIPTION.as_slice()],
    )
    .await?
    {
        prescriptions
            .entry(r.try_get("house_id")?)
            .or_default()
            .push((r.try_get("violation_type")?, r.try_get("deadline_date")?));
    }
    let mut events: HashMap<i64, Vec<Event>> = HashMap::new();
    for r in db::rows(
        db,
        "select appeal_id, type, payload, due_date from events where appeal_id = any($1) order by id",
        &[&ids],
    )
    .await?
    {
        events.entry(r.try_get("appeal_id")?).or_default().push(Event {
            kind: r.try_get("type")?,
            payload: r.try_get("payload")?,
            due_date: r.try_get("due_date")?,
        });
    }

    let n = rows.len();
    let (mut scores, mut severities, mut days_left) = (
        Vec::with_capacity(n),
        Vec::with_capacity(n),
        Vec::with_capacity(n),
    );
    let (mut reasons, mut uk_statuses, mut citizen_statuses) = (
        Vec::with_capacity(n),
        Vec::with_capacity(n),
        Vec::with_capacity(n),
    );
    let (mut uk_dues, mut knm_dates, mut inspect_dues) = (
        Vec::with_capacity(n),
        Vec::with_capacity(n),
        Vec::with_capacity(n),
    );
    for (r, id) in rows.iter().zip(&ids) {
        let subsubject: Option<String> = r.try_get("subsubject")?;
        let code: Option<String> = r.try_get("problem_code")?;
        let house_id: Option<i64> = r.try_get("house_id")?;
        let t = tracks(events.get(id).map_or(&[], Vec::as_slice), today);
        // предписание по такому же нарушению важнее; иначе — с ближайшим сроком
        let prescription = house_id
            .and_then(|h| prescriptions.get(&h))
            .and_then(|list| {
                let same = list.iter().find(|(violation, _)| *violation == subsubject);
                let (_, deadline) = same.or(list.first())?;
                Some(Prescription {
                    same: same.is_some(),
                    deadline: (*deadline)?,
                })
            });
        let problem = app.types.describe(
            code.as_deref().unwrap_or(""),
            subsubject.as_deref().unwrap_or(""),
        );
        let ctx = ScoreContext {
            other_applicants: others
                .get(id)
                .copied()
                .unwrap_or(0)
                .try_into()
                .unwrap_or(i32::MAX),
            repeat_applicant: repeat.contains(id),
            prescription,
            // проверка назначена — срок инспектора выполнен и приоритет не поднимает; у обращения на этапе
            // администратора срока проверки инспектору нет, пока его не передали
            inspection_planned: t.knm_date.is_some() || r.try_get::<_, &str>("stage")? == "admin",
            uk_rating: r.try_get("rating_score")?,
            manual: t.manual.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        };
        let s = score(&problem, r.try_get("received")?, today, &ctx, &app.types);
        scores.push(s.score);
        severities.push(s.severity);
        days_left.push(s.days_left);
        reasons.push(serde_json::to_value(&s.reasons).unwrap_or(Value::Null));
        uk_statuses.push(t.uk_status);
        citizen_statuses.push(t.citizen_status);
        uk_dues.push(t.uk_due);
        knm_dates.push(t.knm_date);
        inspect_dues.push(s.inspect_due);
    }
    // одна команда на все строки; порядок строк тот же, в каком их отдал первый запрос
    db::exec(
        db,
        "insert into appeal_state (appeal_id, as_of, score, severity, days_left, reasons, uk_status, citizen_status, uk_due, knm_date, inspect_due)
           select t.appeal_id, $2::date, t.score, t.severity, t.days_left, t.reasons, t.uk_status, t.citizen_status, t.uk_due, t.knm_date, t.inspect_due
           from unnest($1::bigint[], $3::int[], $4::int[], $5::int[], $6::jsonb[], $7::text[], $8::text[], $9::date[], $10::date[], $11::date[])
                with ordinality as t (appeal_id, score, severity, days_left, reasons, uk_status, citizen_status, uk_due, knm_date, inspect_due, n)
           order by t.n
           on conflict (appeal_id) do update set as_of = excluded.as_of, score = excluded.score, severity = excluded.severity,
             days_left = excluded.days_left, reasons = excluded.reasons, uk_status = excluded.uk_status,
             citizen_status = excluded.citizen_status, uk_due = excluded.uk_due, knm_date = excluded.knm_date,
             inspect_due = excluded.inspect_due",
        &[&ids, &today, &scores, &severities, &days_left, &reasons, &uk_statuses, &citizen_statuses, &uk_dues, &knm_dates, &inspect_dues],
    )
    .await?;
    Ok(n as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(kind: &str, payload: Value, due: Option<&str>) -> Event {
        Event {
            kind: kind.to_string(),
            payload,
            due_date: due.map(|d| d.parse().expect("дата")),
        }
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().expect("дата")
    }

    #[test]
    fn statuses_follow_the_journal() {
        let today = day("2026-11-17");
        let t = tracks(&[], today);
        assert_eq!(
            (
                t.uk_status,
                t.citizen_status,
                t.uk_due,
                t.knm_date,
                t.manual
            ),
            ("нет запроса", "нет ответа", None, None, 0)
        );

        let mut log = vec![event("uk_letter_sent", json!({}), None)];
        assert_eq!(tracks(&log, today).uk_status, "письмо направлено");
        log.push(event("uk_request_sent", json!({}), Some("2026-11-20")));
        // письмо после запроса статус не меняет
        log.push(event("uk_letter_sent", json!({}), None));
        let t = tracks(&log, today);
        assert_eq!(
            (t.uk_status, t.uk_due),
            ("ждём ответ", Some(day("2026-11-20")))
        );
        assert_eq!(tracks(&log, day("2026-11-20")).uk_status, "ждём ответ");
        assert_eq!(
            tracks(&log, day("2026-11-21")).uk_status,
            "ответа нет, срок вышел"
        );

        log.push(event(
            "uk_answered",
            json!({"fixed": false, "note": "течёт"}),
            None,
        ));
        log.push(event("knm_planned", json!({"date": "2026-11-24"}), None));
        log.push(event("citizen_answered", json!({"final": 0}), None));
        log.push(event("priority_adjusted", json!({"delta": 20}), None));
        log.push(event("priority_adjusted", json!({"delta": "-5"}), None));
        log.push(event("priority_adjusted", json!({"delta": 2.9}), None));
        log.push(event("assigned", json!({"inspector": 3}), None));
        let t = tracks(&log, day("2026-11-30"));
        assert_eq!((t.uk_status, t.uk_due), ("не устранено", None));
        assert_eq!(
            (t.citizen_status, t.knm_date, t.manual),
            ("промежуточный ответ", Some(day("2026-11-24")), 17)
        );

        log.push(event("uk_answered", json!({"fixed": true}), None));
        log.push(event("citizen_answered", json!({"final": true}), None));
        let t = tracks(&log, today);
        assert_eq!(
            (t.uk_status, t.citizen_status),
            ("устранено", "итоговый ответ")
        );
    }

    #[test]
    fn json_values_like_python() {
        assert!(
            truthy(Some(&json!(true)))
                && truthy(Some(&json!("нет")))
                && truthy(Some(&json!(0.5)))
                && truthy(Some(&json!([0])))
        );
        assert!(
            !truthy(None)
                && !truthy(Some(&json!(null)))
                && !truthy(Some(&json!(0)))
                && !truthy(Some(&json!("")))
                && !truthy(Some(&json!({})))
        );
        assert_eq!(
            iso_date(Some(&json!("2026-11-24"))),
            Some(day("2026-11-24"))
        );
        assert_eq!(iso_date(Some(&json!("20261124"))), Some(day("2026-11-24")));
        assert_eq!(iso_date(Some(&json!("24.11.2026"))), None);
        assert_eq!(iso_date(Some(&json!("2026-11-31"))), None);
        assert_eq!(iso_date(Some(&json!(20261124))), None);
        assert_eq!(iso_date(None), None);
    }
}
