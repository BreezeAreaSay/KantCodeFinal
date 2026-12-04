//! Дома: сводка для карточки обращения, карточка дома, лента, поиск по адресу и «горячие» дома.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Datelike, NaiveDate};
use deadpool_postgres::GenericClient;
use inspector_domain::text::{short, without_greeting, words};
use inspector_dto::{
    EventType, HotHouseRow, HouseDetail, HouseSearchItem, HouseStats, HouseSummary, HouseUk,
    ManagementRecord, MonthCount, Prescription, TimelineItem, TimelineKind, TopicCount,
};
use serde_json::Value;
use tokio_postgres::types::ToSql;

use crate::app::{AppState, ddmmyyyy, event_title};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::params::{Query, path_int};
use crate::queue::{QUEUE_SQL, queue_rows};
use crate::recompute::truthy;

/// Сводка по дому; `None` — дома нет.
pub async fn house_summary(
    db: &impl GenericClient,
    house_id: Option<i64>,
    today: NaiveDate,
) -> ApiResult<Option<HouseSummary>> {
    let Some(house_id) = house_id.filter(|&id| id != 0) else {
        return Ok(None);
    };
    let Some(h) = db::opt(
        db,
        "select h.id, h.address, h.territory, h.year_built, h.lat, h.lon, h.registry_address, h.aliases, h.uk_inn, h.uk_match,
                c.name as uk_name, c.email as uk_email, c.phone as uk_phone, c.rating_score, c.rating_rank
           from houses h left join companies c on c.inn = h.uk_inn where h.id = $1",
        &[&house_id],
    )
    .await?
    else {
        return Ok(None);
    };
    let st = db::one(
        db,
        "select count(*) filter (where received >= $1::date - 90) as appeals_90d,
                count(distinct applicant) filter (where received >= $2::date - 90) as applicants_90d,
                count(*) as appeals_total, min(received) as first_appeal
           from appeals where house_id = $3",
        &[&today, &today, &house_id],
    )
    .await?;
    let topics = db::rows(
        db,
        "select subsubject as topic, count(*) n from appeals where house_id = $1 and received >= $2::date - 90 group by 1 order by 2 desc, 1 limit 5",
        &[&house_id, &today],
    )
    .await?;
    let prescriptions = db::rows(
        db,
        "select id, violation_type, requirement, issued_date, deadline_date, check_date, status, is_demo, appeal_id from prescriptions where house_id = $1 and status in ('действует', 'срок истёк, проверка не проведена') order by deadline_date, id",
        &[&house_id],
    )
    .await?;
    // прототип живёт в своём «сегодня»: записи реестра с более поздними датами ещё не случились
    let history = db::rows(
        db,
        "select uk_inn, uk_name, start_date,
                case when end_date <= $1 then end_date end as end_date,
                case when excluded_date <= $1 then excluded_date end as excluded_date,
                case when excluded_date <= $1 then exclusion_basis end as exclusion_basis
           from house_management where house_id = $2 and (start_date is null or start_date <= $1)
           order by start_date desc nulls last",
        &[&today, &house_id],
    )
    .await?;

    let uk_match: Option<String> = h.try_get("uk_match")?;
    let uk = match h.try_get::<_, Option<String>>("uk_inn")? {
        Some(inn) if !inn.is_empty() => Some(HouseUk {
            inn,
            name: h
                .try_get::<_, Option<String>>("uk_name")?
                .unwrap_or_default(),
            email: h.try_get("uk_email")?,
            phone: h.try_get("uk_phone")?,
            rating_score: h.try_get("rating_score")?,
            rating_rank: h.try_get("rating_rank")?,
            source: uk_match.clone(),
        }),
        _ => None,
    };
    Ok(Some(HouseSummary {
        id: h.try_get("id")?,
        address: h.try_get("address")?,
        territory: h.try_get("territory")?,
        year_built: h.try_get("year_built")?,
        lat: h.try_get("lat")?,
        lon: h.try_get("lon")?,
        registry_address: h.try_get("registry_address")?,
        aliases: h
            .try_get::<_, Option<Vec<String>>>("aliases")?
            .unwrap_or_default(),
        uk,
        uk_note: uk_match,
        management_history: history
            .iter()
            .map(|r| {
                Ok(ManagementRecord {
                    uk_inn: r.try_get("uk_inn")?,
                    uk_name: r.try_get("uk_name")?,
                    start_date: r.try_get("start_date")?,
                    end_date: r.try_get("end_date")?,
                    excluded_date: r.try_get("excluded_date")?,
                    exclusion_basis: r.try_get("exclusion_basis")?,
                })
            })
            .collect::<ApiResult<_>>()?,
        stats: HouseStats {
            appeals_90d: st.try_get("appeals_90d")?,
            applicants_90d: st.try_get("applicants_90d")?,
            appeals_total: st.try_get("appeals_total")?,
            first_appeal: st.try_get("first_appeal")?,
            topics_90d: topics
                .iter()
                .map(|r| {
                    Ok(TopicCount {
                        topic: r.try_get("topic")?,
                        n: r.try_get("n")?,
                    })
                })
                .collect::<ApiResult<_>>()?,
        },
        active_prescriptions: prescriptions
            .iter()
            .map(|r| {
                Ok(Prescription {
                    id: r.try_get("id")?,
                    violation_type: r.try_get("violation_type")?,
                    requirement: r.try_get("requirement")?,
                    issued_date: r.try_get("issued_date")?,
                    deadline_date: r.try_get("deadline_date")?,
                    check_date: r.try_get("check_date")?,
                    status: r.try_get("status")?,
                    is_demo: r.try_get("is_demo")?,
                    appeal_id: r.try_get("appeal_id")?,
                })
            })
            .collect::<ApiResult<_>>()?,
    }))
}

/// Текст действия для ленты: заметка, а если её нет — текст письма. У шагов цепочки предписания — итог словами.
fn event_text(kind: &str, payload: &Value) -> String {
    let yes = |key: &str| payload.get(key).and_then(Value::as_bool).unwrap_or(false);
    let head = match kind {
        "knm_done" => Some(if yes("violation") { "Нарушение выявлено" } else { "Нарушений не выявлено" }.to_string()),
        "prescription_issued" => {
            let number = payload.get("number").and_then(Value::as_str).unwrap_or("");
            let until = payload.get("deadline").and_then(Value::as_str).unwrap_or("");
            Some(format!("№ {number}, срок исполнения до {until}. {}", payload.get("requirement").and_then(Value::as_str).unwrap_or("")))
        }
        "prescription_checked" => Some(if yes("fixed") { "Предписание исполнено, нарушение устранено" } else { "Предписание не исполнено" }.to_string()),
        _ => None,
    };
    if let Some(head) = head {
        let note = payload.get("note").and_then(Value::as_str).unwrap_or("").trim();
        return short(&if note.is_empty() { head } else { format!("{head}. {note}") }, 220);
    }
    plain_event_text(payload)
}

fn plain_event_text(payload: &Value) -> String {
    let text = ["note", "body"]
        .into_iter()
        .map(|key| payload.get(key))
        .find(|value| truthy(*value))
        .flatten();
    match text {
        Some(Value::String(s)) => short(s, 220),
        Some(other) => short(&other.to_string(), 220),
        None => String::new(),
    }
}

/// Лента дома: обращения, действия, дела и предписания одним списком, от новых к старым.
pub async fn house_timeline(
    db: &impl GenericClient,
    house_id: Option<i64>,
    limit: i64,
    exclude_appeal: Option<i64>,
) -> ApiResult<Vec<TimelineItem>> {
    let Some(house_id) = house_id.filter(|&id| id != 0) else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for r in db::rows(
        db,
        "select id, received, subsubject, description, answer, applicant, is_open from appeals where house_id = $1 order by received desc, id desc limit $2",
        &[&house_id, &limit],
    )
    .await?
    {
        let id: i64 = r.try_get("id")?;
        if Some(id) == exclude_appeal {
            continue;
        }
        let answer: Option<String> = r.try_get("answer")?;
        items.push(TimelineItem {
            date: Some(r.try_get("received")?),
            kind: TimelineKind::Appeal,
            appeal_id: Some(id),
            title: r.try_get("subsubject")?,
            text: short(r.try_get("description")?, 220),
            open: Some(r.try_get("is_open")?),
            // в ответах встречается обращение по имени и отчеству: в ленте дома оно не нужно
            answer: Some(
                answer
                    .filter(|a| !a.is_empty())
                    .map(|a| short(&without_greeting(&a), 260)),
            ),
            demo: None,
        });
    }
    for r in db::rows(
        db,
        "select e.event_date, e.type, e.payload, e.appeal_id from events e where e.house_id = $1 and e.appeal_id is distinct from $2 order by e.id desc limit $3",
        &[&house_id, &exclude_appeal, &limit],
    )
    .await?
    {
        let kind: String = r.try_get("type")?;
        let kind_raw = kind.clone();
        let title = match kind.parse::<EventType>() {
            Ok(known) => event_title(known).to_string(),
            Err(_) => kind,
        };
        items.push(TimelineItem {
            date: Some(r.try_get("event_date")?),
            kind: TimelineKind::Action,
            appeal_id: r.try_get("appeal_id")?,
            title: Some(title),
            text: event_text(&kind_raw, &r.try_get::<_, Value>("payload")?),
            open: None,
            answer: None,
            demo: None,
        });
    }
    for r in db::rows(
        db,
        "select case_date, article, org_name, trigger, decision, fine::float8 as fine from cases where house_id = $1 order by case_date desc, id desc",
        &[&house_id],
    )
    .await?
    {
        let text_or = |name: &str, missing: &str| -> ApiResult<String> {
            Ok(r.try_get::<_, Option<String>>(name)?.unwrap_or_else(|| missing.to_string()))
        };
        let fine = r.try_get::<_, Option<f64>>("fine")?.filter(|&f| f != 0.0);
        let fine = fine.map(|f| format!(", {:.0} ₽", f.trunc())).unwrap_or_default();
        // пустые повод и итог прежний сервер печатает словом «None»: повторяем
        let text = format!(
            "{}; повод: {}; итог: {}{fine}",
            text_or("org_name", "")?,
            text_or("trigger", "None")?,
            text_or("decision", "None")?
        );
        let title = format!("Дело об административном правонарушении, {}", text_or("article", "")?);
        items.push(TimelineItem {
            date: r.try_get("case_date")?,
            kind: TimelineKind::Case,
            appeal_id: None,
            title: Some(title.trim_matches([',', ' ']).to_string()),
            text,
            open: None,
            answer: None,
            demo: None,
        });
    }
    for r in db::rows(
        db,
        "select id, number, issued_date, deadline_date, status, violation_type, requirement, is_demo, appeal_id from prescriptions where house_id = $1 order by issued_date desc, id",
        &[&house_id],
    )
    .await?
    {
        let none = || "None".to_string();
        let text_of = |name: &str| -> ApiResult<String> {
            Ok(r.try_get::<_, Option<String>>(name)?.unwrap_or_else(none))
        };
        let deadline: NaiveDate = r.try_get("deadline_date")?;
        items.push(TimelineItem {
            date: r.try_get("issued_date")?,
            kind: TimelineKind::Prescription,
            appeal_id: r.try_get("appeal_id")?,
            // выданному из обращения — его номер, демонстрационному — номер записи, как раньше
            title: Some(format!(
                "Предписание {}: {}",
                if r.try_get::<_, bool>("is_demo")? {
                    r.try_get::<_, String>("id")?
                } else {
                    r.try_get::<_, Option<String>>("number")?.unwrap_or(r.try_get::<_, String>("id")?)
                },
                text_of("violation_type")?
            )),
            text: format!(
                "{}. Срок до {}, статус: {}",
                text_of("requirement")?,
                ddmmyyyy(deadline),
                text_of("status")?
            ),
            open: None,
            answer: None,
            demo: Some(r.try_get("is_demo")?),
        });
    }
    // сортировка устойчивая: записи одного дня остаются в порядке «обращения, действия, дела, предписания»
    items.sort_by_key(|item| std::cmp::Reverse(item.date.unwrap_or(NaiveDate::MIN)));
    items.truncate(usize::try_from(limit).unwrap_or(0));
    Ok(items)
}

pub async fn house_timeline_total(db: &impl GenericClient, house_id: i64) -> ApiResult<i64> {
    Ok(db::one(
        db,
        "select (select count(*) from appeals where house_id = $1) + (select count(*) from events where house_id = $1)
                + (select count(*) from cases where house_id = $1) + (select count(*) from prescriptions where house_id = $1) as n",
        &[&house_id],
    )
    .await?
    .try_get("n")?)
}

/// Обращения по месяцам за два года, включая месяцы без обращений. `sql` отдаёт пары (первый день месяца, число);
/// его параметры — начало периода, «сегодня» и `key`.
pub async fn month_series(
    db: &impl GenericClient,
    today: NaiveDate,
    sql: &str,
    key: &(dyn ToSql + Sync),
) -> ApiResult<Vec<MonthCount>> {
    let december = today.month() == 12;
    let (first_year, first_month) = (
        today.year() - 2 + i32::from(december),
        today.month() % 12 + 1,
    );
    let first = NaiveDate::from_ymd_opt(first_year, first_month, 1)
        .ok_or_else(|| ApiError::internal("«Сегодня» вне календаря"))?;
    let mut got = std::collections::HashMap::new();
    for r in db::rows(db, sql, &[&first, &today, key]).await? {
        got.insert(r.try_get::<_, NaiveDate>("m")?, r.try_get::<_, i64>("n")?);
    }
    let mut out = Vec::with_capacity(24);
    let (mut y, mut m) = (first_year, first_month);
    while (y, m) <= (today.year(), today.month()) {
        let n = NaiveDate::from_ymd_opt(y, m, 1).and_then(|d| got.get(&d).copied());
        out.push(MonthCount {
            month: format!("{y}-{m:02}"),
            n: n.unwrap_or(0),
        });
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    Ok(out)
}

/// Дома, в адресе или в известных написаниях которых есть все слова запроса.
pub async fn houses_like(
    db: &impl GenericClient,
    search: &str,
    limit: i64,
) -> ApiResult<Vec<HouseSearchItem>> {
    let patterns: Vec<String> = words(&search.replace(',', " "))
        .map(|w| format!("%{w}%"))
        .collect();
    if patterns.is_empty() {
        return Ok(Vec::new());
    }
    let condition = (1..=patterns.len())
        .map(|n| {
            format!(
                "(h.address || ' ' || coalesce(array_to_string(h.aliases, ' '), '')) ilike ${n}"
            )
        })
        .collect::<Vec<_>>()
        .join(" and ");
    let sql = format!(
        "select h.id, h.address, h.territory, h.municipality, c.name as uk_name
           from houses h left join companies c on c.inn = h.uk_inn where {condition}
           order by (h.municipality = '27701000') desc, (h.houseguid is null), length(h.address), h.address limit ${}",
        patterns.len() + 1
    );
    let mut params: Vec<&(dyn ToSql + Sync)> = patterns.iter().map(|p| p as _).collect();
    params.push(&limit);
    db::rows(db, &sql, &params)
        .await?
        .iter()
        .map(|r| {
            Ok(HouseSearchItem {
                id: r.try_get("id")?,
                address: r.try_get("address")?,
                territory: r.try_get("territory")?,
                municipality: r.try_get("municipality")?,
                uk_name: r.try_get("uk_name")?,
            })
        })
        .collect()
}

/// Дома, где за 90 дней писали разные жильцы: все темы и все территории.
pub async fn hot_houses(
    db: &impl GenericClient,
    today: NaiveDate,
    limit: i64,
) -> ApiResult<Vec<HotHouseRow>> {
    db::rows(
        db,
        "select h.id as house_id, h.address, h.territory, h.uk_inn, c.name as uk_name,
                count(*) as appeals_90d, count(distinct a.applicant) as applicants_90d,
                (select count(*) from appeals o where o.house_id = h.id and o.is_open) as open,
                max(a.received) as last_received
           from appeals a join houses h on h.id = a.house_id left join companies c on c.inn = h.uk_inn
           where a.received >= $1::date - 90 group by h.id, c.name
           order by applicants_90d desc, appeals_90d desc, h.id limit $2",
        &[&today, &limit],
    )
    .await?
    .iter()
    .map(|r| {
        Ok(HotHouseRow {
            house_id: r.try_get("house_id")?,
            address: r.try_get("address")?,
            territory: r.try_get("territory")?,
            uk_inn: r.try_get("uk_inn")?,
            uk_name: r.try_get("uk_name")?,
            appeals_90d: r.try_get("appeals_90d")?,
            applicants_90d: r.try_get("applicants_90d")?,
            open: r.try_get("open")?,
            last_received: r.try_get("last_received")?,
        })
    })
    .collect()
}

/// `GET /api/houses/hot`: дома, на которые за 90 дней жаловались разные жильцы.
pub async fn get_hot_houses(
    State(app): State<AppState>,
    q: Query,
) -> ApiResult<Json<Vec<HotHouseRow>>> {
    let limit = q.int_within("limit", 30, Some(1), Some(100))?;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    Ok(Json(hot_houses(&db, today, limit).await?))
}

/// `GET /api/houses`: поиск дома по адресу.
pub async fn find_houses(
    State(app): State<AppState>,
    q: Query,
) -> ApiResult<Json<Vec<HouseSearchItem>>> {
    let limit = q.int_within("limit", 15, Some(0), Some(50))?;
    let db = app.pool.get().await?;
    Ok(Json(
        houses_like(&db, q.text("search").unwrap_or(""), limit).await?,
    ))
}

/// `GET /api/houses/{id}`: карточка дома.
pub async fn get_house(
    State(app): State<AppState>,
    Path(house_id): Path<String>,
) -> ApiResult<Json<HouseDetail>> {
    let house_id = path_int(&house_id, "Номер дома")?;
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let Some(summary) = house_summary(&db, Some(house_id), today).await? else {
        return Err(ApiError::not_found("Дом не найден"));
    };
    let monthly = month_series(
        &db,
        today,
        "select date_trunc('month', received)::date as m, count(*) n from appeals where received between $1 and $2 and house_id = $3 group by 1",
        &house_id,
    )
    .await?;
    let opened = db::rows(
        &db,
        &format!("{QUEUE_SQL} where a.is_open and a.house_id = $1 order by s.score desc, a.received, a.id"),
        &[&house_id],
    )
    .await?;
    Ok(Json(HouseDetail {
        summary,
        monthly,
        open_appeals: queue_rows(&db, &app, &opened).await?,
        timeline: house_timeline(&db, Some(house_id), 60, None).await?,
        timeline_total: house_timeline_total(&db, house_id).await?,
    }))
}
