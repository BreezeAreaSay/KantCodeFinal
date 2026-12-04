//! Закрепление инспекторов за округами и раздача обращений по округам.
//!
//! - `inspector districts` (и сервер при запуске, если таблица пуста) закрепляет 22 округа за инспекторами
//!   пропорционально открытым обращениям: [`seed`];
//! - новое обращение уходит наименее загруженному из закреплённых за его округом: [`pick`];
//! - `inspector rebalance` раздаёт открытые обращения заново по тому же правилу и пишет передачи в журнал:
//!   [`rebalance_open`].

use std::collections::BTreeMap;

use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::districts::{self, DISTRICTS};
use inspector_domain::workload::{Pools, Share, least_loaded, rebalance};
use inspector_dto::{EventType, InspectorId};
use serde_json::json;
use tokio_postgres::Row;

use crate::app::App;
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::events::record_event;
use crate::recompute::recompute;

/// Столбцы, по которым определяется округ обращения; запрос соединяет `appeals a` и `left join houses h`.
/// Псевдонимы с приставкой `loc_`: у вызывающего запроса свои `address` и `territory`, и они не должны путаться.
pub const LOCATE_COLUMNS: &str = "coalesce(h.municipality, '') as loc_house, coalesce(h.territory, '') as loc_territory,
    coalesce(a.municipality, '') as loc_code, coalesce(a.address, h.address, '') as loc_address";

/// Код округа (пять знаков ОКТМО) по строке запроса со столбцами [`LOCATE_COLUMNS`]; `None` — округ не определился.
pub fn row_district(row: &Row) -> ApiResult<Option<&'static str>> {
    let found = districts::locate(
        row.try_get("loc_house")?,
        row.try_get("loc_territory")?,
        row.try_get("loc_code")?,
        row.try_get("loc_address")?,
    );
    Ok(found.map(|i| DISTRICTS[i].0))
}

/// Округ нового обращения: по дому (если он найден), муниципалитету и адресу из обращения.
pub async fn locate_new(
    db: &impl GenericClient,
    house_id: Option<i64>,
    municipality: &str,
    address: Option<&str>,
) -> ApiResult<Option<&'static str>> {
    let house = match house_id {
        Some(id) => db::opt(db, "select municipality, coalesce(territory, '') as territory, address from houses where id = $1", &[&id]).await?,
        None => None,
    };
    let (house_code, territory, house_address): (String, String, String) = match &house {
        Some(row) => (row.try_get("municipality")?, row.try_get("territory")?, row.try_get("address")?),
        None => Default::default(),
    };
    // как в базе: адрес обращения главнее адреса дома
    let address = address.unwrap_or(&house_address);
    Ok(districts::locate(&house_code, &territory, municipality, address).map(|i| DISTRICTS[i].0))
}

/// Кто за каким округом закреплён: код округа → номера инспекторов. Таблицы может не быть (база загружена до
/// появления закрепления, сервер ещё не запускался): тогда закрепления нет и раздача идёт по всем.
pub async fn load_pools(db: &impl GenericClient) -> ApiResult<Pools> {
    // ошибка запроса внутри транзакции её же и оборвёт: наличие таблицы проверяем заранее
    let exists = db::one(db, "select to_regclass('inspector_districts') is not null as ok", &[]).await?;
    let mut pools = Pools::new();
    if !exists.try_get::<_, bool>("ok")? {
        return Ok(pools);
    }
    let rows = db::rows(db, "select district_code, inspector_id from inspector_districts order by 1, 2", &[]).await?;
    for row in rows {
        pools.entry(row.try_get("district_code")?).or_default().push(row.try_get("inspector_id")?);
    }
    Ok(pools)
}

/// Закреплённые за округом; пусто, если округ не определился или за ним никого нет.
pub fn pool<'p>(pools: &'p Pools, district: Option<&str>) -> &'p [InspectorId] {
    district.and_then(|d| pools.get(d)).map_or(&[], Vec::as_slice)
}

/// Кому отдать новое обращение округа `district`: наименее загруженному из закреплённых за ним, иначе — из всех.
/// `open` — открытых у каждого инспектора; выбранному счёт растёт, чтобы подряд пришедшие не ушли одному.
pub fn pick(pools: &Pools, district: Option<&str>, open: &mut [(InspectorId, i64)]) -> Option<InspectorId> {
    let who = least_loaded(pool(pools, district), open)?;
    if let Some(entry) = open.iter_mut().find(|(id, _)| *id == who) {
        entry.1 += 1;
    }
    Some(who)
}

/// Создаёт таблицу закрепления, если её ещё нет (база загружена прежней версией загрузчика).
pub async fn ensure_table(db: &impl GenericClient) -> ApiResult<()> {
    db.batch_execute(include_str!("../../../db/districts.sql")).await?;
    Ok(())
}

/// Закрепление одного инспектора для отчёта.
pub struct Assignment {
    pub name: String,
    pub districts: Vec<&'static str>,
    /// Открытых обращений в его округах (общие округа считаются у каждого, кто за ними закреплён).
    pub open: i64,
}

/// Открытых обращений по округам, по порядку [`DISTRICTS`], и без определённого округа.
async fn open_by_district(db: &impl GenericClient) -> ApiResult<([i64; 22], i64)> {
    let rows = db::rows(
        db,
        &format!("select {LOCATE_COLUMNS}, count(*) as n from appeals a left join houses h on h.id = a.house_id where a.is_open group by 1, 2, 3, 4"),
        &[],
    )
    .await?;
    let mut open = [0i64; 22];
    let mut unknown = 0;
    for row in rows {
        let n: i64 = row.try_get("n")?;
        match row_district(&row)?.and_then(districts::index_of) {
            Some(i) => open[i] += n,
            None => unknown += n,
        }
    }
    Ok((open, unknown))
}

/// Закрепляет округа за инспекторами. Без `force` ничего не делает, если закрепление уже есть: так сервер при запуске
/// не затирает правки. С `force` закрепляет заново. `city` — сколько инспекторов отдать Калининграду вместо пропорции
/// по обращениям. Возвращает закрепление, если оно записано.
pub async fn seed(db: &impl GenericClient, force: bool, city: Option<usize>) -> ApiResult<Option<Vec<Assignment>>> {
    ensure_table(db).await?;
    let filled: i64 = db::one(db, "select count(*) as n from inspector_districts", &[]).await?.try_get("n")?;
    if filled > 0 && !force {
        return Ok(None);
    }
    let people = db::rows(db, "select id, name from inspectors order by id", &[]).await?;
    if people.is_empty() {
        return Ok(None);
    }
    let (open, _) = open_by_district(db).await?;
    let split = districts::assign(&open, people.len(), city);
    db::exec(db, "delete from inspector_districts", &[]).await?;
    let mut table = Vec::with_capacity(people.len());
    for (row, codes) in people.iter().zip(split) {
        let id: InspectorId = row.try_get("id")?;
        for code in &codes {
            db::exec(db, "insert into inspector_districts (inspector_id, district_code) values ($1, $2)", &[&id, code]).await?;
        }
        let load = codes.iter().filter_map(|c| districts::index_of(c)).map(|i| open[i]).sum();
        table.push(Assignment { name: row.try_get("name")?, districts: codes, open: load });
    }
    Ok(Some(table))
}

/// Закрепление в виде таблицы для консоли: «Инспектор 1: Калининград».
pub fn describe(table: &[Assignment]) -> String {
    table
        .iter()
        .map(|a| {
            let names: Vec<String> = a.districts.iter().filter_map(|c| districts::index_of(c)).map(districts::short_name).collect();
            format!("  {:<14} {} (открытых в этих округах: {})", a.name, names.join(", "), a.open)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Итог разовой раздачи.
pub struct Rebalanced {
    /// Открытых обращений всего.
    pub open: usize,
    /// Остались у своих инспекторов: назначено контрольное мероприятие, КНМ ведёт один человек.
    pub kept: usize,
    /// Передано другому инспектору.
    pub moved: usize,
    /// Наименьшее и наибольшее число открытых у инспектора до и после.
    pub before: (i64, i64),
    pub after: (i64, i64),
    /// Без округа: определились только по нагрузке.
    pub no_district: usize,
}

fn spread(load: &BTreeMap<InspectorId, i64>) -> (i64, i64) {
    (load.values().copied().min().unwrap_or(0), load.values().copied().max().unwrap_or(0))
}

/// Разовая раздача открытых обращений по округам: каждое достаётся наименее загруженному из закреплённых за его округом.
/// С `apply = false` только считает. Обращения с назначенным контрольным мероприятием остаются у своих.
/// Каждая передача пишется в журнал событием «передано» без автора (его нет: решила система) с пометкой в заметке.
pub async fn rebalance_open(db: &impl GenericClient, app: &App, today: NaiveDate, apply: bool) -> ApiResult<Rebalanced> {
    let pools = load_pools(db).await?;
    if pools.is_empty() {
        return Err(ApiError::bad_request("Округа за инспекторами не закреплены: сначала выполните `inspector districts`"));
    }
    let inspectors: Vec<InspectorId> = db::rows(db, "select id from inspectors order by id", &[]).await?
        .iter().map(|r| r.try_get("id")).collect::<Result<_, _>>()?;
    let rows = db::rows(
        db,
        &format!(
            "select a.id, a.house_id, a.assignee, coalesce(s.knm_date is not null, false) as fixed, {LOCATE_COLUMNS}
               from appeals a left join houses h on h.id = a.house_id left join appeal_state s on s.appeal_id = a.id
              where a.is_open order by a.id"
        ),
        &[],
    )
    .await?;
    let mut shares = Vec::with_capacity(rows.len());
    let mut houses = std::collections::HashMap::new();
    let mut before: BTreeMap<InspectorId, i64> = inspectors.iter().map(|&id| (id, 0)).collect();
    for row in &rows {
        let id: i64 = row.try_get("id")?;
        let current: Option<InspectorId> = row.try_get("assignee")?;
        if let Some(entry) = current.and_then(|c| before.get_mut(&c)) {
            *entry += 1;
        }
        houses.insert(id, row.try_get::<_, Option<i64>>("house_id")?);
        shares.push(Share { id, district: row_district(row)?.map(str::to_string), current, fixed: row.try_get("fixed")? });
    }
    let moves = rebalance(&inspectors, &pools, &shares);
    let mut after = before.clone();
    let district_of: std::collections::HashMap<i64, Option<&str>> = shares.iter().map(|s| (s.id, s.district.as_deref())).collect();
    let current_of: std::collections::HashMap<i64, Option<InspectorId>> = shares.iter().map(|s| (s.id, s.current)).collect();
    for &(id, to) in &moves {
        if let Some(entry) = current_of[&id].and_then(|c| after.get_mut(&c)) {
            *entry -= 1;
        }
        *after.entry(to).or_default() += 1;
    }
    if apply && !moves.is_empty() {
        for &(id, to) in &moves {
            let payload = json!({
                "inspector": to,
                "from": current_of[&id],
                "district": district_of[&id],
                "note": "Раздача по округам",
                "source": "rebalance",
            });
            record_event(db, app, (id, houses[&id]), EventType::Assigned, &payload, None, today).await?;
        }
        let ids: Vec<i64> = moves.iter().map(|m| m.0).collect();
        recompute(db, app, Some(&ids), today).await?;
    }
    Ok(Rebalanced {
        open: shares.len(),
        kept: shares.iter().filter(|s| s.fixed).count(),
        moved: moves.len(),
        before: spread(&before),
        after: spread(&after),
        no_district: shares.iter().filter(|s| s.district.is_none() || pool(&pools, s.district.as_deref()).is_empty()).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pools() -> Pools {
        [("27510".to_string(), vec![17]), ("27701".to_string(), vec![1, 2, 3])].into()
    }

    #[test]
    fn new_appeal_goes_to_the_least_loaded_of_its_district() {
        let mut open = vec![(1, 5), (2, 3), (3, 3), (17, 40)];
        // Калининград: у 2 и 3 по три — меньший номер; следующее уходит уже третьему
        assert_eq!(pick(&pools(), Some("27701"), &mut open), Some(2));
        assert_eq!(pick(&pools(), Some("27701"), &mut open), Some(3));
        // у единственного закреплённого за округом, хоть он и самый загруженный
        assert_eq!(pick(&pools(), Some("27510"), &mut open), Some(17));
        assert_eq!(open, [(1, 5), (2, 4), (3, 4), (17, 41)]);
    }

    #[test]
    fn unknown_district_or_empty_pool_goes_to_everyone() {
        let fresh = || vec![(1, 5), (2, 3), (17, 1)];
        assert_eq!(pick(&pools(), None, &mut fresh()), Some(17));
        assert_eq!(pick(&pools(), Some("27999"), &mut fresh()), Some(17));
        assert_eq!(pick(&Pools::new(), Some("27701"), &mut fresh()), Some(17));
        assert_eq!(pick(&pools(), Some("27701"), &mut []), None);
    }

    #[test]
    fn assignment_is_printed_by_short_names() {
        let table = [Assignment { name: "Инспектор 3".into(), districts: vec!["27701", "27725"], open: 7 }];
        assert_eq!(describe(&table), "  Инспектор 3    Калининград, Светловский (открытых в этих округах: 7)");
    }
}
