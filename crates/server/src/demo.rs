//! `inspector demo`: правдоподобная неделя работы инспекторов для показа — запросы в УК, ответы «устранено» и
//! «не устранено», проверки, ответы заявителям и закрытые обращения. Без неё «Итог недели» и «За вчера и сегодня»
//! на главной пустые: в выгрузке есть обращения, но нет ни одного действия инспектора.
//!
//! Действия пишутся тем же путём, что из интерфейса (`record_event`), с датами прошлой недели и пометкой
//! `"demo": true` в журнале. Повторно не добавляет. Убрать: `inspector-loader load` или `deploy/install.sh --reload`.

use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_dto::{EventType, InspectorId};
use serde_json::{Value, json};

use crate::app::{App, plus_days};
use crate::db;
use crate::error::ApiResult;
use crate::events::record_event;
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

pub async fn seed(db: &impl GenericClient, app: &App) -> Result<Done, String> {
    let failed = |e: crate::error::ApiError| e.detail;
    let today = db::today_of(db).await.map_err(failed)?;
    let already: i64 = db::one(db, "select count(*) as n from events where payload->>'demo' = 'true'", &[])
        .await
        .map_err(failed)?
        .try_get("n")
        .map_err(|e| e.to_string())?;
    if already > 0 {
        return Err(format!(
            "Демо-действия уже добавлены ({already} записей). Чтобы начать заново: bin/inspector-loader load (или deploy/install.sh --reload), затем bin/inspector demo."
        ));
    }

    let inspectors: Vec<InspectorId> = db::rows(db, "select distinct assignee from appeals where is_open and assignee is not null order by 1", &[])
        .await
        .map_err(failed)?
        .iter()
        .map(|r| r.try_get("assignee"))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;

    let mut done = Done::default();
    for who in inspectors {
        let appeals: Vec<Appeal> = db::rows(
            db,
            "select a.id, a.house_id from appeals a join appeal_state s on s.appeal_id = a.id
              where a.is_open and a.assignee = $1 and s.uk_status = 'нет запроса'
                and exists (select 1 from houses h where h.id = a.house_id and h.uk_inn is not null)
              order by s.score desc, a.received, a.id",
            &[&who],
        )
        .await
        .map_err(failed)?
        .iter()
        .map(|r| Ok(Appeal { id: r.try_get("id")?, house_id: r.try_get("house_id")? }))
        .collect::<Result<_, tokio_postgres::Error>>()
        .map_err(|e| e.to_string())?;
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
                let knm = d(2).format("%Y-%m-%d").to_string();
                put(db, app, a, EventType::KnmPlanned, json!({ "date": knm }), (who, next), &mut done).await.map_err(failed)?;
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
