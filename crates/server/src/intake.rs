//! Приём обращения: обезличивание, тип проблемы, поиск дома по адресу, исполнитель, запись в базу и задание для модели.
//! Одна дорога для обращения, введённого вручную, и для строк загруженного файла.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::address::{
    HouseFit, house_fits, norm_house, norm_street, split_appeal_address, street_type,
};
use inspector_domain::anonymize::{Found, extract_apartment, scrub};
use inspector_domain::intake::house_address;
use inspector_domain::text::{strip, words};
use inspector_domain::workload::Pools;
use inspector_dto::{AppealDetail, InspectorId, NewAppealBody};
use tokio_postgres::Row;

use crate::app::{App, AppState};
use crate::appeal::appeal_detail;
use crate::db;
use crate::error::ApiResult;
use crate::load::open_by_inspector;
use crate::territory;
use crate::params::{Body, inspector_id};
use crate::recompute::recompute;

/// Калининград: муниципалитет по умолчанию.
pub const DEFAULT_MUNICIPALITY: &str = "27701000";

/// Дом в памяти одной загрузки файла: те же строчные написания, по которым дом ищет база.
struct HouseEntry {
    id: i64,
    address: String,
    aliases: Vec<String>,
    /// Дом есть в реестре: при одинаковом адресе такой дом важнее заведённого по обращению.
    in_registry: bool,
    low: String,
    aliases_low: String,
}

impl HouseEntry {
    fn read(r: &Row) -> ApiResult<Self> {
        let address: String = r.try_get("address")?;
        let aliases: Vec<String> = r
            .try_get::<_, Option<Vec<String>>>("aliases")?
            .unwrap_or_default();
        Ok(HouseEntry {
            id: r.try_get("id")?,
            in_registry: r.try_get::<_, Option<&str>>("houseguid")?.is_some(),
            low: address.to_lowercase(),
            aliases_low: aliases.join(" ").to_lowercase(),
            address,
            aliases,
        })
    }
}

/// Память одной загрузки файла: дома и нагрузка специалистов читаются из базы один раз, а не на каждой строке.
pub struct Batch {
    /// Дома по муниципалитетам, по номерам.
    houses: HashMap<String, Vec<HouseEntry>>,
    /// Муниципалитет и адрес -> найденный дом.
    found: HashMap<(String, Option<String>), Option<i64>>,
    /// Сколько открытых обращений у каждого специалиста, с учётом уже розданных из файла.
    load: Vec<(InspectorId, i64)>,
    /// Кто за каким округом закреплён.
    pools: Pools,
}

impl Batch {
    pub async fn new(db: &impl GenericClient) -> ApiResult<Self> {
        let mut houses: HashMap<String, Vec<HouseEntry>> = HashMap::new();
        for r in db::rows(
            db,
            "select id, municipality, address, aliases, houseguid from houses order by id",
            &[],
        )
        .await?
        {
            houses
                .entry(r.try_get("municipality")?)
                .or_default()
                .push(HouseEntry::read(&r)?);
        }
        Ok(Batch {
            houses,
            found: HashMap::new(),
            load: open_by_inspector(db).await?,
            pools: territory::load_pools(db).await?,
        })
    }
}

/// Дом по адресу из обращения: сначала как написано (в том числе среди известных написаний), потом по улице и номеру.
///
/// `houses` — дома муниципалитета, уже прочитанные из базы: при загрузке файла база на каждой строке не спрашивается.
async fn find_house(
    db: &impl GenericClient,
    municipality: &str,
    address: &str,
    houses: Option<&[HouseEntry]>,
) -> ApiResult<Option<i64>> {
    if address.is_empty() {
        return Ok(None);
    }
    let address = strip(address);
    let exact = match houses {
        None => db::opt(
            db,
            "select id from houses where municipality = $1 and (lower(address) = lower($2) or $3 = any(aliases)) order by houseguid nulls last limit 1",
            &[&municipality, &address, &address],
        )
        .await?
        .map(|row| row.try_get("id"))
        .transpose()?,
        Some(houses) => {
            let low = address.to_lowercase();
            let mut same = houses
                .iter()
                .filter(|h| h.low == low || h.aliases.iter().any(|a| a == address));
            let first = same.next();
            // дом из реестра важнее; среди равных — с меньшим номером
            first
                .filter(|h| h.in_registry)
                .or_else(|| same.find(|h| h.in_registry))
                .or(first)
                .map(|h| h.id)
        }
    };
    if exact.is_some() {
        return Ok(exact);
    }
    let (street, house) = split_appeal_address(address);
    let (asked, name, kind) = (
        norm_house(&house),
        norm_street(&street),
        street_type(&street),
    );
    let Some(key) = words(&name).next_back().filter(|_| asked.is_some()) else {
        return Ok(None);
    };
    // дома, в адресе или написаниях которых есть последнее слово улицы: (номер дома, адрес, написания)
    let near: Vec<(i64, String, Vec<String>)> = match houses {
        None => {
            let pattern = format!("%{key}%");
            db::rows(
                db,
                "select id, address, aliases from houses where municipality = $1
                   and (lower(address) like $2 or lower(coalesce(array_to_string(aliases, ' '), '')) like $3)",
                &[&municipality, &pattern, &pattern],
            )
            .await?
            .iter()
            .map(|r| {
                let aliases: Option<Vec<String>> = r.try_get("aliases")?;
                Ok((r.try_get("id")?, r.try_get("address")?, aliases.unwrap_or_default()))
            })
            .collect::<ApiResult<_>>()?
        }
        Some(houses) => houses
            .iter()
            .filter(|h| h.low.contains(key) || h.aliases_low.contains(key))
            .map(|h| (h.id, h.address.clone(), h.aliases.clone()))
            .collect(),
    };
    // сначала полное название улицы, потом последнее слово («юрия гагарина» и «гагарина»); в каждом — точный номер, потом диапазон
    let mut found: [HashSet<i64>; 4] = Default::default();
    for (id, own, aliases) in &near {
        for variant in std::iter::once(own).chain(aliases) {
            let (street2, house2) = split_appeal_address(variant);
            let Some(fit) = house_fits(asked.as_ref(), norm_house(&house2).as_ref()) else {
                continue;
            };
            let name2 = norm_street(&street2);
            if street_type(&street2) == kind && words(&name2).next_back() == Some(key) {
                let bucket = usize::from(name2 != name) * 2 + usize::from(fit == HouseFit::Range);
                found[bucket].insert(*id);
            }
        }
    }
    let first = found.into_iter().find(|ids| !ids.is_empty());
    // несколько разных домов — не угадываем
    Ok(first
        .filter(|ids| ids.len() == 1)
        .and_then(|ids| ids.into_iter().next()))
}

/// Дом обращения: найденный по адресу, а если такого нет — новая запись без УК.
///
/// При загрузке файла (`batch`) дом не заводится, когда в адресе нет номера: в выгрузках бывает одна улица,
/// и такое обращение остаётся без дома.
async fn house_for(
    db: &impl GenericClient,
    municipality: &str,
    address: Option<&str>,
    mut batch: Option<&mut Batch>,
) -> ApiResult<Option<i64>> {
    let key = (municipality.to_string(), address.map(str::to_string));
    if let Some(known) = batch.as_ref().and_then(|batch| batch.found.get(&key)) {
        return Ok(*known);
    }
    let address = address.unwrap_or("");
    let known_houses = batch.as_ref().map(|batch| {
        batch
            .houses
            .get(municipality)
            .map_or(&[][..], Vec::as_slice)
    });
    let mut house_id = find_house(db, municipality, address, known_houses).await?;
    let without_number = || norm_house(&split_appeal_address(strip(address)).1).is_none();
    if house_id.is_none() && !address.is_empty() && !(batch.is_some() && without_number()) {
        let territory: Option<String> = db::opt(
            db,
            "select territory from houses where municipality = $1 and territory is not null limit 1",
            &[&municipality],
        )
        .await?
        .map(|r| r.try_get("territory"))
        .transpose()?;
        let row = db::one(
            db,
            "insert into houses (municipality, territory, address, uk_match) values ($1, $2, $3, 'нет')
               on conflict (municipality, address) do update set address = excluded.address
               returning id, address, aliases, houseguid",
            &[&municipality, &territory, &strip(address)],
        )
        .await?;
        house_id = Some(row.try_get("id")?);
        if let Some(batch) = batch.as_deref_mut() {
            batch
                .houses
                .entry(municipality.to_string())
                .or_default()
                .push(HouseEntry::read(&row)?);
        }
    }
    if let Some(batch) = batch {
        batch.found.insert(key, house_id);
    }
    Ok(house_id)
}

/// Кому отдать новое обращение: тому из закреплённых за округом дома, кто уже ведёт открытые обращения по этому дому
/// (обращения одного дома держит один инспектор); если таких нет — наименее загруженному из закреплённых, а если округ
/// не определился или за ним никого нет, — наименее загруженному из всех.
///
/// `batch` — загрузка файла: число открытых и закрепление уже прочитаны, счёт ведётся в памяти.
async fn pick_assignee(
    db: &impl GenericClient,
    (house_id, municipality, address): (Option<i64>, &str, Option<&str>),
    batch: Option<&mut Batch>,
) -> ApiResult<Option<InspectorId>> {
    let district = territory::locate_new(db, house_id.filter(|&id| id != 0), municipality, address).await?;
    // кто уже ведёт открытые обращения этого дома: в загрузке файла сюда попадают и обращения, добавленные выше
    let holders = territory::house_holders(db, house_id).await?;
    Ok(match batch {
        Some(batch) => territory::pick(&batch.pools, district, &mut batch.load, &holders),
        None => {
            let pools = territory::load_pools(db).await?;
            let mut open = open_by_inspector(db).await?;
            territory::pick(&pools, district, &mut open, &holders)
        }
    })
}

/// Новое обращение, как оно приходит в общую дорогу.
pub struct Incoming<'a> {
    pub text: &'a str,
    pub address: Option<&'a str>,
    pub house_id: Option<i64>,
    pub municipality: &'a str,
    pub applicant: Option<&'a str>,
    pub topic: Option<&'a str>,
    pub source: &'a str,
    /// `None` — исполнителя открытому обращению подбирает сервер.
    pub assignee: Option<InspectorId>,
    /// `None` — «сегодня».
    pub received: Option<NaiveDate>,
    pub subject: Option<&'a str>,
    pub answer: Option<&'a str>,
    pub is_open: bool,
}

pub struct Added {
    pub id: i64,
    pub personal_data_found: Found,
}

/// Общая дорога нового обращения, введённого вручную или загруженного файлом: обезличивание, тип проблемы, дом,
/// запись в базу и задание для модели. Приоритет считает вызывающий: для файла — один раз в конце.
pub async fn add_appeal(
    db: &impl GenericClient,
    app: &App,
    today: NaiveDate,
    new: Incoming<'_>,
    mut batch: Option<&mut Batch>,
) -> ApiResult<Added> {
    let clean = scrub(new.text);
    let topic = new.topic.filter(|t| !t.is_empty());
    let problem = app.types.classify(&clean.text, topic.unwrap_or(""));
    let mut apartment = clean.apartment;
    let mut address = new.address.map(str::to_string);
    if let Some(raw) = new.address.filter(|a| !a.is_empty()) {
        if apartment.as_deref().is_none_or(str::is_empty) {
            apartment = extract_apartment(raw);
        }
        address = Some(house_address(raw));
    }
    let house_id = match new.house_id.filter(|&id| id != 0) {
        // номер дома пришёл из подсказки: проверяем, что такой дом есть, иначе база ответит ошибкой связи
        Some(id) => {
            if db::opt(db, "select 1 from houses where id = $1", &[&id]).await?.is_none() {
                return Err(crate::error::ApiError::bad_request("Дом не найден: выберите адрес из подсказок заново"));
            }
            Some(id)
        }
        None => {
            house_for(
                db,
                new.municipality,
                address.as_deref(),
                batch.as_deref_mut(),
            )
            .await?
        }
    };
    let mut assignee = new.assignee;
    if new.is_open && assignee.is_none() {
        assignee = pick_assignee(db, (house_id, new.municipality, address.as_deref()), batch).await?;
    }
    let row = db::one(
        db,
        "insert into appeals (source, received, subject, subsubject, municipality, house_id, address, applicant, description, answer, apartment,
                              problem_code, problem_by, is_open, assignee)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'правила', $13, $14) returning id",
        &[
            &new.source,
            &new.received.unwrap_or(today),
            &new.subject,
            &topic.unwrap_or(&problem.label),
            &new.municipality,
            &house_id,
            &address,
            &new.applicant,
            &new.text,
            &new.answer,
            &apartment,
            &problem.code,
            &new.is_open,
            &assignee.filter(|_| new.is_open),
        ],
    )
    .await?;
    let id: i64 = row.try_get("id")?;
    if new.is_open {
        db::exec(
            db,
            "insert into jobs (kind, appeal_id) values ('analyze', $1)",
            &[&id],
        )
        .await?;
    }
    Ok(Added {
        id,
        personal_data_found: clean.found,
    })
}

fn parse_body(body: &Body) -> ApiResult<NewAppealBody> {
    Ok(NewAppealBody {
        text: body.text("text")?,
        address: body.text_opt("address")?,
        house_id: body.int_opt("house_id")?,
        municipality: body.text_or_default("municipality")?,
        applicant: body.text_opt("applicant")?,
        topic: body.text_opt("topic")?,
        source: body.text_or_default("source")?,
        assignee: body.int_or_default("assignee")?.map(inspector_id),
    })
}

/// `POST /api/appeals`: новое обращение сразу получает тип проблемы, приоритет и место в очереди.
pub async fn create_appeal(
    State(app): State<AppState>,
    body: Body,
) -> ApiResult<Json<AppealDetail>> {
    let body = parse_body(&body)?;
    let mut client = app.pool.get().await?;
    let tx = client.transaction().await?;
    let today = db::today_of(&tx).await?;
    let new = add_appeal(
        &tx,
        &app,
        today,
        Incoming {
            text: &body.text,
            address: body.address.as_deref(),
            house_id: body.house_id,
            municipality: body.municipality.as_deref().unwrap_or(DEFAULT_MUNICIPALITY),
            applicant: body.applicant.as_deref(),
            topic: body.topic.as_deref(),
            source: body.source.as_deref().unwrap_or("ввод вручную"),
            // исполнителя подбирает сервер: наименее загруженный из закреплённых за округом дома
            assignee: None,
            received: None,
            subject: Some("Многоквартирные дома"),
            answer: None,
            is_open: true,
        },
        None,
    )
    .await?;
    recompute(&tx, &app, Some(&[new.id]), today).await?;
    let mut detail = appeal_detail(&tx, &app, new.id).await?;
    detail.personal_data_found = Some(
        new.personal_data_found
            .iter()
            .map(|(what, n)| (what.to_string(), n as i64))
            .collect(),
    );
    tx.commit().await?;
    Ok(Json(detail))
}
