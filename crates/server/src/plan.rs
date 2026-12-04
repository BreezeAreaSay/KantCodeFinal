//! «Мой день», вторая половина: план на сегодня, точки для карты, «одним письмом», неделя, итоги.
//! Всё считается из того же, что видит инспектор в очереди и карточке: шаг дела — тот же `next_step`.

use std::collections::HashMap;

use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::steps::{self, Chain, Related, StepState};
use inspector_dto::{
    AppealId, Batch, DeadlineItem, HotHouse, HotPoint, HouseId, InspectorId, MapPoint, PlanItem,
    QueueItem, Since, WeekDay, WeekResult,
};

use crate::app::plus_days;
use crate::db;
use crate::error::ApiResult;

/// Сколько открытых дел показываем в плане; остальные — одной строкой «не горят».
const PLAN_MAX: usize = 8;
/// После скольких дел вставляются выезды: срочное по обращениям — раньше дороги.
const VISITS_AFTER: usize = 3;

pub struct Extra {
    pub plan: Vec<PlanItem>,
    pub plan_rest: i64,
    pub map: Vec<MapPoint>,
    pub hot_points: Vec<HotPoint>,
    pub batches: Vec<Batch>,
    pub week: Vec<WeekDay>,
    pub since: Since,
    pub result: WeekResult,
}

/// Выезды дня одной строкой плана.
pub struct Trips {
    pub count: i64,
    pub km: Option<f64>,
    pub first: Option<String>,
}

fn about(item: &QueueItem) -> String {
    let address = item.address.as_deref().filter(|a| !a.trim().is_empty()).unwrap_or("адрес не указан");
    format!("{} · {address}", item.problem.label)
}

/// Главная причина, кроме самой тяжести и сезона: «Норматив устранения — 1 сутки, прошло 28 дней».
fn main_reason(item: &QueueItem) -> Option<String> {
    item.reasons
        .iter()
        .find(|r| matches!(r.code.as_str(), "norm" | "reply" | "prescription" | "others" | "repeat"))
        .map(|r| r.text.clone())
}

/// Дело попадает в план на сегодня: его нельзя отложить.
fn is_today(code: &str, item: &QueueItem, today: NaiveDate) -> bool {
    match code {
        // ждём ответ УК: дело появляется, когда срок ответа подошёл
        "uk_answered" => item.uk_due.is_some_and(|d| d <= today),
        "knm_planned" | "closed" | "knm_done" | "prescription_issue" => true,
        // проверку исполнения ставят в план, когда подошёл её день; раньше она видна в сроках и выездах
        "prescription_check" => item.prescription_check.is_some_and(|d| d <= today),
        _ => item.severity.0 >= 3 || item.days_left <= 2,
    }
}

fn done_title(kind: &str) -> &'static str {
    match kind {
        "uk_request_sent" => "Запрос в УК отправлен",
        "uk_letter_sent" => "Письмо в УК направлено",
        "uk_answered" => "Ответ УК отмечен",
        "citizen_answered" => "Ответ заявителю отправлен",
        "knm_planned" => "Проверка назначена",
        "knm_done" => "Итог проверки отмечен",
        "prescription_issued" => "Предписание выдано",
        "prescription_checked" => "Исполнение предписания проверено",
        _ => "Обращение закрыто",
    }
}

pub async fn extra(
    db: &impl GenericClient,
    today: NaiveDate,
    assignee: InspectorId,
    items: &[QueueItem],
    deadlines: &[DeadlineItem],
    trips: Trips,
    hot: &[HotHouse],
) -> ApiResult<Extra> {
    // другие открытые обращения тех же домов: нужны шагу «по дому уже ждут ответ УК»
    let houses: Vec<HouseId> = items.iter().filter_map(|i| i.house_id).collect();
    let mut related: HashMap<HouseId, Vec<(AppealId, Option<String>, String)>> = HashMap::new();
    for r in db::rows(
        db,
        "select a.id, a.house_id, a.problem_code, s.uk_status from appeals a join appeal_state s on s.appeal_id = a.id
           where a.is_open and a.house_id = any($1) order by s.score desc, a.id",
        &[&houses],
    )
    .await?
    {
        related.entry(r.try_get("house_id")?).or_default().push((
            r.try_get("id")?,
            r.try_get("problem_code")?,
            r.try_get("uk_status")?,
        ));
    }

    // сделанное сегодня — сверху плана
    let mut plan: Vec<PlanItem> = Vec::new();
    for r in db::rows(
        db,
        "select e.type, e.appeal_id, a.address, a.problem_code, coalesce(s.severity, 0) as severity
           from events e join appeals a on a.id = e.appeal_id left join appeal_state s on s.appeal_id = a.id
          where e.author = $1 and e.event_date = $2
            and e.type in ('uk_request_sent', 'uk_letter_sent', 'uk_answered', 'citizen_answered', 'knm_planned', 'knm_done', 'prescription_issued', 'prescription_checked', 'closed')
          order by e.id",
        &[&assignee, &today],
    )
    .await?
    {
        let kind: String = r.try_get("type")?;
        let appeal_id: AppealId = r.try_get("appeal_id")?;
        let label = items
            .iter()
            .find(|i| i.id == appeal_id)
            .map(|i| i.problem.label.clone())
            .unwrap_or_else(|| "Обращение".to_string());
        let address: Option<String> = r.try_get("address")?;
        let severity: i32 = r.try_get("severity")?;
        plan.push(PlanItem {
            code: kind.clone(),
            title: done_title(&kind).to_string(),
            about: format!("{label} · {}", address.unwrap_or_else(|| "адрес не указан".into())),
            why: String::new(),
            appeal_id: Some(appeal_id),
            severity: severity.clamp(0, 3) as u8,
            days_left: None,
            done: true,
        });
    }

    let mut open: Vec<PlanItem> = Vec::new();
    let mut rest = 0i64;
    for item in items {
        let rel: Vec<Related<'_>> = item
            .house_id
            .and_then(|h| related.get(&h))
            .map(|v| {
                v.iter()
                    .filter(|(id, _, _)| *id != item.id)
                    .map(|(id, code, status)| Related {
                        id: *id,
                        same_problem: code.as_deref() == Some(item.problem.code.as_str()),
                        uk_status: status.as_str(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let by_chain = (item.citizen_status.as_str() != "итоговый ответ")
            .then(|| {
                steps::chain_step(
                    &Chain {
                        status: item.chain.as_str(),
                        number: item.prescription_number.as_deref(),
                        deadline: item.prescription_deadline,
                        check: item.prescription_check,
                    },
                    item.knm_date,
                    today,
                    item.reply_due,
                )
            })
            .flatten();
        let step = by_chain.unwrap_or_else(|| {
            steps::next_step(
                &StepState {
                    uk_status: item.uk_status.as_str(),
                    citizen_status: item.citizen_status.as_str(),
                    uk_due: item.uk_due,
                    knm_date: item.knm_date,
                },
                item.uk.as_ref().map(|u| u.name.as_str()),
                &rel,
                item.reply_due,
            )
        });
        if !is_today(&step.code, item, today) || open.len() >= PLAN_MAX {
            rest += 1;
            continue;
        }
        // в плане строка короче, чем кнопка в карточке
        let title = match step.code.as_str() {
            "uk_request" => step.title.replace("Запросить управляющую компанию", "Запрос в УК"),
            "choose_uk" => "Выбрать УК".to_string(),
            "uk_answered" => "Отметить ответ УК".to_string(),
            _ => step.title.clone(),
        };
        let why = match step.code.as_str() {
            "uk_request" | "citizen_answer" => main_reason(item).unwrap_or(step.why),
            _ => step.why,
        };
        open.push(PlanItem {
            code: step.code,
            title,
            about: about(item),
            why,
            appeal_id: Some(item.id),
            severity: item.severity.0,
            days_left: Some(item.days_left),
            done: false,
        });
    }
    if trips.count > 0 {
        let at = open.len().min(VISITS_AFTER);
        let km = trips.km.map(|k| format!(", около {} км", k.round())).unwrap_or_default();
        open.insert(
            at,
            PlanItem {
                code: "visits".into(),
                title: format!("Выезды: {}", plural_addresses(trips.count)),
                about: trips.first.map(|a| format!("Первый — {a}{km}")).unwrap_or_default(),
                why: String::new(),
                appeal_id: None,
                severity: 0,
                days_left: None,
                done: false,
            },
        );
    }
    plan.extend(open);

    // карта: открытые обращения специалиста с координатами дома
    let map = db::rows(
        db,
        "select a.id, s.severity, h.lat, h.lon from appeals a join appeal_state s on s.appeal_id = a.id
           join houses h on h.id = a.house_id
          where a.is_open and a.stage = 'inspector' and a.assignee = $1 and h.lat is not null and h.lon is not null order by s.score desc",
        &[&assignee],
    )
    .await?
    .iter()
    .map(|r| {
        let severity: i32 = r.try_get("severity")?;
        let appeal_id: AppealId = r.try_get("id")?;
        let item = items.iter().find(|i| i.id == appeal_id);
        Ok(MapPoint {
            appeal_id,
            severity: severity.clamp(0, 3) as u8,
            lat: r.try_get("lat")?,
            lon: r.try_get("lon")?,
            label: item.map(|i| i.problem.label.clone()).unwrap_or_default(),
            address: item.and_then(|i| i.address.clone()),
            days_left: item.map_or(0, |i| i.days_left),
            house_id: item.and_then(|i| i.house_id),
        })
    })
    .collect::<ApiResult<Vec<_>>>()?;
    let hot_ids: Vec<HouseId> = hot.iter().map(|h| h.house_id).collect();
    let mut hot_points = Vec::new();
    for r in db::rows(
        db,
        "select id, lat, lon from houses where id = any($1) and lat is not null and lon is not null",
        &[&hot_ids],
    )
    .await?
    {
        hot_points.push(HotPoint { house_id: r.try_get("id")?, lat: r.try_get("lat")?, lon: r.try_get("lon")? });
    }

    // одним письмом: без запроса в УК, одна и та же компания дома
    let mut groups: Vec<(String, Batch)> = Vec::new();
    for item in items.iter().filter(|i| i.uk_status.as_str() == "нет запроса") {
        let (key, title) = match (&item.uk, item.house_id) {
            (Some(uk), _) => (format!("uk:{}", uk.inn), uk.name.clone()),
            // без УК общий запрос не отправить: такие обращения сюда не попадают
            (None, _) => continue,
        };
        let address = item.address.clone().unwrap_or_default();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, b)) => {
                b.appeal_ids.push(item.id);
                if !address.is_empty() && !b.addresses.contains(&address) {
                    b.addresses.push(address);
                }
            }
            None => groups.push((
                key,
                Batch { title, appeal_ids: vec![item.id], addresses: [address].into_iter().filter(|a| !a.is_empty()).collect() },
            )),
        }
    }
    let mut batches: Vec<Batch> = groups.into_iter().map(|(_, b)| b).filter(|b| b.appeal_ids.len() >= 2).collect();
    batches.sort_by_key(|b| std::cmp::Reverse(b.appeal_ids.len()));
    batches.truncate(3);

    let week = (1..=7)
        .map(|d| {
            let day = plus_days(today, d);
            WeekDay { day, n: deadlines.iter().filter(|i| i.date == day).count() as i64 }
        })
        .collect();

    let since_day = plus_days(today, -1);
    let s = db::one(
        db,
        "select count(*) filter (where e.type = 'uk_answered' and a.assignee = $1) as uk_answers,
                count(*) filter (where e.type in ('assigned', 'handed_over') and e.payload->>'inspector' = $1::text) as assigned,
                count(*) filter (where e.type = 'closed' and e.author = $1) as closed
           from events e left join appeals a on a.id = e.appeal_id where e.event_date >= $2",
        &[&assignee, &since_day],
    )
    .await?;
    let fresh: Vec<&QueueItem> = items.iter().filter(|i| i.received >= since_day).collect();
    let since = Since {
        new_appeals: fresh.len() as i64,
        new_urgent: fresh.iter().filter(|i| i.severity.0 >= 3).count() as i64,
        uk_answers: s.try_get("uk_answers")?,
        assigned: s.try_get("assigned")?,
        closed: s.try_get("closed")?,
    };

    let w = db::one(
        db,
        "select count(*) filter (where type = 'uk_answered') as uk_answered,
                count(*) filter (where type = 'uk_answered'
                                 and coalesce(payload->>'fixed', '') not in ('', 'false', '0', 'null')) as uk_fixed,
                count(*) filter (where type = 'uk_request_sent') as uk_requests,
                count(*) filter (where type = 'knm_planned') as knm_planned,
                count(*) filter (where type = 'closed') as closed
           from events where author = $1 and event_date > $2",
        &[&assignee, &plus_days(today, -7)],
    )
    .await?;
    let result = WeekResult {
        uk_answered: w.try_get("uk_answered")?,
        uk_fixed: w.try_get("uk_fixed")?,
        uk_requests: w.try_get("uk_requests")?,
        knm_planned: w.try_get("knm_planned")?,
        closed: w.try_get("closed")?,
    };

    Ok(Extra { plan, plan_rest: rest, map, hot_points, batches, week, since, result })
}

/// «6 адресов», «1 адрес», «3 адреса».
fn plural_addresses(n: i64) -> String {
    let (a, b) = (n % 100, n % 10);
    let word = if (11..=14).contains(&a) {
        "адресов"
    } else if b == 1 {
        "адрес"
    } else if (2..=4).contains(&b) {
        "адреса"
    } else {
        "адресов"
    };
    format!("{n} {word}")
}

#[cfg(test)]
mod tests {
    use super::plural_addresses;

    #[test]
    fn addresses() {
        assert_eq!(plural_addresses(1), "1 адрес");
        assert_eq!(plural_addresses(3), "3 адреса");
        assert_eq!(plural_addresses(6), "6 адресов");
        assert_eq!(plural_addresses(12), "12 адресов");
        assert_eq!(plural_addresses(21), "21 адрес");
    }
}
