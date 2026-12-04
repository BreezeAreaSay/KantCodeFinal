//! Этап обращения: у администратора или у инспектора.
//!
//! Новые обращения и загруженные из выгрузки лежат у администратора (`appeals.stage = 'admin'`), инспектору их
//! передаёт администратор из «Входящих». Для показа разовая раздача [`distribute`] (`inspector stages`) расставляет
//! уже загруженные обращения так, чтобы у инспекторов было что делать:
//!
//! - обращение, по которому инспектор уже действовал (запрос или письмо в УК, ответ УК, ответ заявителю, КНМ),
//!   по дому которого действует предписание или у которого назначено КНМ, — сразу у инспектора;
//! - из остальных открытых у инспектора остаётся каждое пятое по приоритету (по обращениям каждого инспектора), чтобы
//!   «Мой день» не опустел и в нём остались срочные; все прочие — у администратора.
//!
//! Действия самого администратора (в журнале у них нет автора) под «инспектор уже действовал» не попадают, кроме
//! передачи инспектору (`handed_over`): переданное остаётся у инспектора и после `--force`.

use deadpool_postgres::GenericClient;

use crate::app::{ACTIVE_PRESCRIPTION, App};
use crate::recompute::recompute;
use crate::db;
use crate::error::ApiResult;

/// Из каждых стольких обращений без действий у инспектора остаётся одно (самое приоритетное из пятёрки).
const KEEP_EVERY: usize = 5;

/// Создаёт столбец этапа, если базу загружали прежней версией: уже лежащие обращения остаются у инспекторов.
pub async fn ensure_column(db: &impl GenericClient) -> ApiResult<()> {
    db.batch_execute(include_str!("../../../db/stages.sql")).await?;
    // столбцы цепочки «КНМ → предписание → проверка» нужны тем же базам, что загружены раньше
    db.batch_execute(include_str!("../../../db/chain.sql")).await?;
    Ok(())
}

/// Все открытые обращения к администратору и пересчёт баллов (без срока проверки инспектору): порядок по приоритету,
/// от которого зависят расстановка и демо, тогда не зависит от прежней расстановки.
pub async fn reset(db: &impl GenericClient, app: &App) -> ApiResult<()> {
    let today = db::today_of(db).await?;
    db::exec(db, "update appeals set stage = 'admin' where is_open and stage <> 'admin'", &[]).await?;
    recompute(db, app, None, today).await?;
    Ok(())
}

/// Итог раздачи для отчёта в консоль.
#[derive(Debug, PartialEq, Eq)]
pub struct Staged {
    /// Открытых обращений.
    pub open: usize,
    /// У инспектора, потому что он уже действовал, действует предписание или назначено КНМ.
    pub with_actions: usize,
    /// У инспектора, чтобы его «Мой день» не опустел.
    pub kept: usize,
    /// У администратора.
    pub admin: usize,
}

/// Одно открытое обращение для раздачи.
struct Row {
    id: i64,
    assignee: Option<i32>,
    score: i32,
    acted: bool,
}

/// Кто из обращений без действий остаётся у инспектора: каждое пятое по приоритету у каждого инспектора.
fn kept(rows: &[Row]) -> Vec<i64> {
    let mut by_inspector: std::collections::BTreeMap<i32, Vec<&Row>> = std::collections::BTreeMap::new();
    for r in rows.iter().filter(|r| !r.acted) {
        if let Some(who) = r.assignee {
            by_inspector.entry(who).or_default().push(r);
        }
    }
    let mut ids = Vec::new();
    for list in by_inspector.values_mut() {
        list.sort_by_key(|r| (std::cmp::Reverse(r.score), r.id));
        ids.extend(list.iter().step_by(KEEP_EVERY).map(|r| r.id));
    }
    ids
}

/// Расставляет открытые обращения по этапам. Без `force` ничего не делает, если у инспекторов уже есть обращения:
/// раздача разовая и не должна возвращать то, что администратор уже передал. С `force` начинает заново. Пишет в базу
/// и пересчитывает состояние: у обращения на этапе администратора нет срока проверки инспектору, поэтому его балл
/// зависит от этапа. Для пробного запуска вызывающий не фиксирует транзакцию. `None` — раздача уже сделана.
pub async fn distribute(db: &impl GenericClient, app: &App, force: bool) -> ApiResult<Option<Staged>> {
    ensure_column(db).await?;
    if !force {
        let done = db::one(db, "select count(*) as n from appeals where is_open and stage = 'inspector'", &[]).await?;
        if done.try_get::<_, i64>("n")? > 0 {
            return Ok(None);
        }
    }
    let today = db::today_of(db).await?;
    if force {
        reset(db, app).await?;
    }
    let active = ACTIVE_PRESCRIPTION.as_slice();
    let rows = db::rows(
        db,
        "select a.id, a.assignee, coalesce(s.score, 0) as score,
                (s.knm_date is not null
                 or exists (select 1 from events e where e.appeal_id = a.id and e.author is not null
                               and e.type in ('uk_request_sent', 'uk_letter_sent', 'uk_answered', 'citizen_answered', 'knm_planned', 'knm_done', 'prescription_issued', 'prescription_checked', 'reopened'))
                 or exists (select 1 from events e where e.appeal_id = a.id and e.type = 'handed_over')
                 or exists (select 1 from prescriptions p where p.house_id = a.house_id and p.status = any($1))) as acted
           from appeals a left join appeal_state s on s.appeal_id = a.id
          where a.is_open order by a.id",
        &[&active],
    )
    .await?;
    let rows: Vec<Row> = rows
        .iter()
        .map(|r| Ok(Row { id: r.try_get("id")?, assignee: r.try_get("assignee")?, score: r.try_get("score")?, acted: r.try_get("acted")? }))
        .collect::<ApiResult<_>>()?;
    let kept = kept(&rows);
    let acted: Vec<i64> = rows.iter().filter(|r| r.acted).map(|r| r.id).collect();
    let staged = Staged { open: rows.len(), with_actions: acted.len(), kept: kept.len(), admin: rows.len() - acted.len() - kept.len() };
    let to_inspector: Vec<i64> = acted.into_iter().chain(kept).collect();
    db::exec(db, "update appeals set stage = 'inspector' where id = any($1)", &[&to_inspector]).await?;
    // у переданных инспектору появляется срок проверки: пересчитываем их приоритет
    recompute(db, app, None, today).await?;
    Ok(Some(staged))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, assignee: Option<i32>, score: i32, acted: bool) -> Row {
        Row { id, assignee, score, acted }
    }

    #[test]
    fn every_fifth_by_priority_stays_with_each_inspector() {
        let mut rows: Vec<Row> = (1..=11).map(|i| row(i, Some(1), 100 - i as i32, false)).collect();
        // у второго инспектора один человек без действий: у него остаётся единственное обращение
        rows.push(row(20, Some(2), 5, false));
        // обращение с действиями и обращение без инспектора в «остаётся» не попадают
        rows.push(row(30, Some(1), 999, true));
        rows.push(row(31, None, 999, false));
        assert_eq!(kept(&rows), vec![1, 6, 11, 20]);
    }
}
