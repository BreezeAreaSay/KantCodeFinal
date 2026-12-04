//! Очередь открытых обращений: строки, счётчики над ней и строка «почему» (`brief`).

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::steps::{self, BriefRow, Chain, UK_PENDING};
use inspector_domain::text::short;
use inspector_dto::{
    Brief, BriefKind, CategoryCount, Counts, ProblemRef, QueueItem, QueueResponse, Reason, UkRef,
};
use tokio_postgres::Row;
use tokio_postgres::types::{Json as PgJson, ToSql};

use crate::app::{self, App, AppState};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::params::{Query, inspector_id};

/// Строки очереди; условие отбора и порядок дописывает вызывающий.
pub const QUEUE_SQL: &str = "
select a.id, a.received, a.source, a.subsubject, a.address, a.house_id, a.assignee, a.problem_code,
       left(a.description, 400) as description, h.territory, h.uk_inn, c.name as uk_name,
       s.as_of, s.score, s.severity, s.days_left, s.reasons, s.uk_status, s.citizen_status, s.uk_due, s.knm_date, s.inspect_due,
       s.chain_status, s.presc_number, s.presc_deadline, s.presc_check
from appeal_state s
join appeals a on a.id = s.appeal_id
left join houses h on h.id = a.house_id
left join companies c on c.inn = h.uk_inn
";

/// Строка [`QUEUE_SQL`] до оформления.
struct Raw {
    id: i64,
    received: NaiveDate,
    source: String,
    subsubject: Option<String>,
    address: Option<String>,
    house_id: Option<i64>,
    assignee: Option<i32>,
    problem_code: Option<String>,
    description: String,
    territory: Option<String>,
    uk_inn: Option<String>,
    uk_name: Option<String>,
    /// День, на который посчитано состояние: от него отсчитаны `days_left` и `inspect_days_left`.
    as_of: NaiveDate,
    score: i32,
    severity: i32,
    days_left: i32,
    reasons: Vec<Reason>,
    uk_status: String,
    citizen_status: String,
    uk_due: Option<NaiveDate>,
    knm_date: Option<NaiveDate>,
    /// Срок инспектора; пусто у строк, посчитанных до его появления.
    inspect_due: Option<NaiveDate>,
    chain_status: String,
    presc_number: Option<String>,
    presc_deadline: Option<NaiveDate>,
    presc_check: Option<NaiveDate>,
}

impl Raw {
    fn read(r: &Row) -> ApiResult<Self> {
        Ok(Raw {
            id: r.try_get("id")?,
            received: r.try_get("received")?,
            source: r.try_get("source")?,
            subsubject: r.try_get("subsubject")?,
            address: r.try_get("address")?,
            house_id: r.try_get("house_id")?,
            assignee: r.try_get("assignee")?,
            problem_code: r.try_get("problem_code")?,
            description: r.try_get("description")?,
            territory: r.try_get("territory")?,
            uk_inn: r.try_get("uk_inn")?,
            uk_name: r.try_get("uk_name")?,
            as_of: r.try_get("as_of")?,
            score: r.try_get("score")?,
            severity: r.try_get("severity")?,
            days_left: r.try_get("days_left")?,
            reasons: r.try_get::<_, PgJson<Vec<Reason>>>("reasons")?.0,
            uk_status: r.try_get("uk_status")?,
            citizen_status: r.try_get("citizen_status")?,
            uk_due: r.try_get("uk_due")?,
            knm_date: r.try_get("knm_date")?,
            inspect_due: r.try_get("inspect_due")?,
            chain_status: r.try_get("chain_status")?,
            presc_number: r.try_get("presc_number")?,
            presc_deadline: r.try_get("presc_deadline")?,
            presc_check: r.try_get("presc_check")?,
        })
    }

    /// Дом есть: пустой номер за дом не считается.
    fn house(&self) -> Option<i64> {
        self.house_id.filter(|&id| id != 0)
    }

    fn problem(&self) -> (Option<&str>, Option<&str>) {
        (self.problem_code.as_deref(), self.subsubject.as_deref())
    }
}

/// Обращение, по которому уже ждут ответ УК: номер, код типа и тема.
type PendingAppeal = (i64, Option<String>, Option<String>);

/// Строки очереди с полем `brief`. Ему нужны два добора: день запроса в УК и запросы по другим обращениям тех же домов.
pub async fn queue_rows(
    db: &impl GenericClient,
    app: &App,
    rows: &[Row],
) -> ApiResult<Vec<QueueItem>> {
    let rows: Vec<Raw> = rows.iter().map(Raw::read).collect::<ApiResult<_>>()?;
    let waiting: Vec<i64> = rows
        .iter()
        .filter(|r| r.uk_status == "ждём ответ")
        .map(|r| r.id)
        .collect();
    let mut sent: HashMap<i64, NaiveDate> = HashMap::new();
    if !waiting.is_empty() {
        for e in db::rows(
            db,
            "select distinct on (appeal_id) appeal_id, event_date from events
               where appeal_id = any($1) and type = 'uk_request_sent' order by appeal_id, id desc",
            &[&waiting],
        )
        .await?
        {
            sent.insert(e.try_get("appeal_id")?, e.try_get("event_date")?);
        }
    }
    let mut houses: Vec<i64> = rows
        .iter()
        .filter(|r| r.uk_status == "нет запроса")
        .filter_map(Raw::house)
        .collect();
    houses.sort_unstable();
    houses.dedup();
    // по дому: (обращение, код типа, тема) тех, по которым уже ждут ответ УК
    let mut pending: HashMap<i64, Vec<PendingAppeal>> = HashMap::new();
    if !houses.is_empty() {
        for o in db::rows(
            db,
            "select a.id, a.house_id, a.problem_code, a.subsubject from appeal_state s join appeals a on a.id = s.appeal_id
               where a.is_open and a.house_id = any($1) and s.uk_status = any($2)",
            &[&houses, &UK_PENDING.as_slice()],
        )
        .await?
        {
            pending.entry(o.try_get("house_id")?).or_default().push((
                o.try_get("id")?,
                o.try_get("problem_code")?,
                o.try_get("subsubject")?,
            ));
        }
    }
    rows.into_iter()
        .map(|r| {
            let asked = r
                .house_id
                .and_then(|h| pending.get(&h))
                .is_some_and(|others| {
                    others.iter().any(|(id, code, topic)| {
                        *id != r.id
                            && app.same_problem((code.as_deref(), topic.as_deref()), r.problem())
                    })
                });
            let texts: Vec<&str> = r
                .reasons
                .iter()
                .map(|reason| reason.text.as_str())
                .collect();
            let mut brief = steps::brief(
                &BriefRow {
                    uk_status: &r.uk_status,
                    uk_due: r.uk_due,
                    knm_date: r.knm_date,
                    has_house: r.house().is_some(),
                    has_uk: r.uk_inn.as_deref().is_some_and(|inn| !inn.is_empty()),
                    reasons: &texts,
                },
                sent.get(&r.id).copied(),
                asked,
            );
            // назначенная проверка в строке важнее; дальше — цепочка предписания, она важнее статуса УК
            if r.knm_date.is_none()
                && let Some(chain) = steps::chain_brief(&Chain {
                    status: &r.chain_status,
                    number: r.presc_number.as_deref(),
                    deadline: r.presc_deadline,
                    check: r.presc_check,
                })
            {
                brief = chain;
            }
            let (severity, severity_label) = app.severity(r.severity)?;
            let inspect_due = app.inspect_due(
                r.inspect_due,
                r.received,
                r.problem_code.as_deref(),
                r.subsubject.as_deref(),
            );
            Ok(QueueItem {
                id: r.id,
                received: r.received,
                source: r.source,
                house_id: r.house_id,
                territory: r.territory,
                text: short(&r.description, 180),
                problem: ProblemRef {
                    label: app.problem_label(r.problem_code.as_deref(), r.subsubject.as_deref()),
                    code: r.problem_code.unwrap_or_default(),
                },
                topic: r.subsubject,
                address: r.address,
                score: r.score,
                severity,
                severity_label,
                days_left: r.days_left,
                reply_due: app.reply_due(r.received),
                inspect_due,
                inspect_days_left: (inspect_due - r.as_of).num_days() as i32,
                reasons: r.reasons,
                uk_status: app::uk_status(&r.uk_status)?,
                citizen_status: app::citizen_status(&r.citizen_status)?,
                uk_due: r.uk_due,
                knm_date: r.knm_date,
                chain: r.chain_status.parse().map_err(|_| ApiError::internal(format!("В базе неизвестный статус цепочки: «{}»", r.chain_status)))?,
                prescription_number: r.presc_number,
                prescription_deadline: r.presc_deadline,
                prescription_check: r.presc_check,
                assignee: r.assignee,
                uk: match (r.uk_inn, r.uk_name) {
                    (Some(inn), Some(name)) if !inn.is_empty() => Some(UkRef { inn, name }),
                    _ => None,
                },
                brief: Brief {
                    kind: match brief.kind {
                        steps::BriefKind::State => BriefKind::State,
                        steps::BriefKind::Flag => BriefKind::Flag,
                        steps::BriefKind::Reason => BriefKind::Reason,
                    },
                    text: brief.text,
                },
            })
        })
        .collect()
}

/// Счётчики над очередью: по всем специалистам или по одному.
pub async fn queue_counts(db: &impl GenericClient, assignee: Option<i32>) -> ApiResult<Counts> {
    const COUNTS: &str = "select count(*) as open,
                   count(*) filter (where s.days_left < 0 and s.severity < 2) as reply_overdue,
                   count(*) filter (where s.days_left between 0 and 5 and s.severity < 2) as reply_soon,
                   count(*) filter (where s.severity >= 2) as urgent,
                   count(*) filter (where s.uk_status = 'ответа нет, срок вышел') as uk_overdue,
                   count(*) filter (where s.uk_status = 'ждём ответ') as uk_waiting
            from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open and a.stage = 'inspector'";
    // специалиста № 0 нет: такой номер, как и пустой, значит «все»
    let r = match assignee.filter(|&a| a != 0) {
        Some(a) => db::one(db, &format!("{COUNTS} and a.assignee = $1"), &[&a]).await?,
        None => db::one(db, COUNTS, &[]).await?,
    };
    Ok(Counts {
        open: r.try_get("open")?,
        reply_overdue: r.try_get("reply_overdue")?,
        reply_soon: r.try_get("reply_soon")?,
        urgent: r.try_get("urgent")?,
        uk_overdue: r.try_get("uk_overdue")?,
        uk_waiting: r.try_get("uk_waiting")?,
    })
}

/// Открытые обращения специалиста, сгруппированные по (код типа, тема): из них считаются категории и отбор по категории.
/// У обращения с известным типом тема в ключе пустая — категорию определяет тип, а тем у типов бывает много.
struct Groups(Vec<(String, String, i64)>);

impl Groups {
    async fn read(db: &impl GenericClient, app: &App, assignee: Option<i32>) -> ApiResult<Self> {
        const GROUPS: &str = "select coalesce(a.problem_code, '') as code,
                   case when a.problem_code = any($1) then '' else coalesce(a.subsubject, '') end as topic,
                   count(*) as n
            from appeal_state s join appeals a on a.id = s.appeal_id where a.is_open and a.stage = 'inspector'";
        const BY: &str = " group by 1, 2";
        let known = known_codes(app);
        let rows = match assignee.filter(|&a| a != 0) {
            Some(a) => {
                db::rows(db, &format!("{GROUPS} and a.assignee = $2{BY}"), &[&known, &a]).await?
            }
            None => db::rows(db, &format!("{GROUPS}{BY}"), &[&known]).await?,
        };
        let mut groups = Vec::with_capacity(rows.len());
        for r in &rows {
            groups.push((r.try_get("code")?, r.try_get("topic")?, r.try_get("n")?));
        }
        Ok(Groups(groups))
    }

    /// Все категории в порядке показа, с числом обращений.
    fn counts(&self, app: &App) -> Vec<CategoryCount> {
        let mut counts: Vec<CategoryCount> = app
            .types
            .categories()
            .iter()
            .map(|c| CategoryCount { code: c.code.clone(), label: c.label.clone(), count: 0 })
            .collect();
        for (code, topic, n) in &self.0 {
            if let Some(found) = app.types.category_of(Some(code), Some(topic))
                && let Some(count) = counts.iter_mut().find(|c| c.code == found.code)
            {
                count.count += n;
            }
        }
        counts
    }

    /// Что отобрать по категории: коды типов и темы обращений без типа.
    fn of_category(&self, app: &App, category: &str) -> (Vec<String>, Vec<String>) {
        let (mut codes, mut topics) = (Vec::new(), Vec::new());
        for (code, topic, _) in &self.0 {
            let is_typed = app.types.by_code(code).is_some();
            if app.types.category_of(Some(code), Some(topic)).is_some_and(|c| c.code == category) {
                if is_typed {
                    codes.push(code.clone());
                } else {
                    topics.push(topic.clone());
                }
            }
        }
        (codes, topics)
    }
}

/// Коды всех типов проблем из конфига.
fn known_codes(app: &App) -> Vec<String> {
    app.types.types().iter().map(|t| t.code.clone()).collect()
}

/// `GET /api/queue`: очередь открытых обращений по приоритету.
pub async fn queue(State(app): State<AppState>, q: Query) -> ApiResult<Json<QueueResponse>> {
    let assignee = q.int("assignee")?.map(inspector_id);
    let territory = q.text("territory").map(str::to_string);
    let severity = q.int("severity")?.map(inspector_id);
    let uk_status = q.text("uk_status").map(str::to_string);
    let citizen_status = q.text("citizen_status").map(str::to_string);
    let (urgent, soon, uk_waiting) = (q.flag("urgent")?, q.flag("soon")?, q.flag("uk_waiting")?);
    let category = q.text("category").map(str::to_string);
    let limit = q.int_within("limit", 50, Some(0), Some(200))?;
    let offset = q.int_within("offset", 0, Some(0), None)?;
    if let Some(code) = category.as_deref()
        && app.types.category(code).is_none()
    {
        return Err(ApiError::bad_request(format!(
            "Категории «{code}» нет в config/problem_types.json"
        )));
    }

    let db = app.pool.get().await?;
    let groups = Groups::read(&db, &app, assignee).await?;
    // отбор по категории: обращения с типом из категории и обращения без типа, чья тема подошла к категории
    let (typed, topics) = category
        .as_deref()
        .map_or_else(Default::default, |code| groups.of_category(&app, code));
    let known = known_codes(&app);

    let mut filter = String::from(" where a.is_open and a.stage = 'inspector'");
    let mut params: Vec<&(dyn ToSql + Sync)> = Vec::new();
    let pending = UK_PENDING.as_slice();
    let conditions: [(&str, Option<&(dyn ToSql + Sync)>); 6] = [
        ("a.assignee = ", assignee.as_ref().map(|v| v as _)),
        ("h.territory = ", territory.as_ref().map(|v| v as _)),
        ("s.severity = ", severity.as_ref().map(|v| v as _)),
        ("s.uk_status = ", uk_status.as_ref().map(|v| v as _)),
        (
            "s.citizen_status = ",
            citizen_status.as_ref().map(|v| v as _),
        ),
        ("s.uk_status = any", uk_waiting.then_some(&pending as _)),
    ];
    for (condition, value) in conditions {
        if let Some(value) = value {
            params.push(value);
            filter.push_str(&format!(" and {condition}(${})", params.len()));
        }
    }
    if category.is_some() {
        let at = params.len();
        params.extend([&typed as &(dyn ToSql + Sync), &known, &topics]);
        filter.push_str(&format!(
            " and (a.problem_code = any(${}) or ((a.problem_code is null or a.problem_code <> all(${})) and coalesce(a.subsubject, '') = any(${})))",
            at + 1,
            at + 2,
            at + 3
        ));
    }
    if urgent {
        filter.push_str(" and s.severity >= 2");
    }
    if soon {
        // срочные уже в своей плашке: в «сроке до 5 дней» их не повторяем
        filter.push_str(" and s.days_left <= 5 and s.severity < 2");
    }

    let total: i64 = db::one(
        &db,
        &format!("select count(*) n from appeal_state s join appeals a on a.id = s.appeal_id left join houses h on h.id = a.house_id{filter}"),
        &params,
    )
    .await?
    .try_get("n")?;
    let page = format!(
        "{QUEUE_SQL}{filter} order by s.score desc, a.received, a.id limit ${} offset ${}",
        params.len() + 1,
        params.len() + 2
    );
    let mut page_params = params.clone();
    page_params.push(&limit);
    page_params.push(&offset);
    let rows = db::rows(&db, &page, &page_params).await?;
    let counts = queue_counts(&db, assignee).await?;
    Ok(Json(QueueResponse {
        total,
        counts,
        categories: groups.counts(&app),
        items: queue_rows(&db, &app, &rows).await?,
    }))
}
