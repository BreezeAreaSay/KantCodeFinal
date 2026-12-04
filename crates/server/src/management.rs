use axum::{Json, extract::{Query, State}};
use inspector_dto::{DepartmentAppeal, DepartmentAppeals, DepartmentRow, DepartmentStats};
use serde::Deserialize;
use std::cmp::Reverse;

use crate::{app::AppState, error::ApiResult};

// Первые пять знаков ОКТМО, наименование округа и его центр.
// Росстат: https://rosstat.gov.ru/storage/mediabank/pr_9-16012025.pdf#page=23
const DISTRICTS: [(&str, &str, &str); 22] = [
    ("27701", "Городской", "калининград"),
    ("27503", "Багратионовский", "багратионовск"),
    ("27705", "Балтийский", "балтийск"),
    ("27506", "Гвардейский", "гвардейск"),
    ("27507", "Гурьевский", "гурьевск"),
    ("27709", "Гусевский", "гусев"),
    ("27510", "Зеленоградский", "зеленоградск"),
    ("27513", "Краснознаменский", "краснознаменск"),
    ("27711", "Ладушкинский", "ладушкин"),
    ("27712", "Мамоновский", "мамоново"),
    ("27514", "Неманский", "неман"),
    ("27515", "Нестеровский", "нестеров"),
    ("27516", "Озёрский", "озёрск"),
    ("27717", "Пионерский", "пионерский"),
    ("27518", "Полесский", "полесск"),
    ("27519", "Правдинский", "правдинск"),
    ("27725", "Светловский", "светлый"),
    ("27734", "Светлогорский", "светлогорск"),
    ("27527", "Славский", "славск"),
    ("27730", "Советский", "советск"),
    ("27539", "Черняховский", "черняховск"),
    ("27740", "Янтарный", "янтарный"),
];

fn district_by_code(value: &str) -> Option<usize> {
    let code: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    if !matches!(code.len(), 8 | 11) || !code.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let prefix = &code[..5];
    DISTRICTS.iter().position(|&(current, _, _)| {
        current == prefix
            // При преобразовании городского или муниципального района в округ
            // менялся тип в третьем разряде, номер муниципалитета сохранялся.
            || (current.starts_with("275") && matches!(&prefix[..3], "276" | "277")
                && current[3..] == prefix[3..])
    })
}

fn district_by_name(value: &str) -> Option<usize> {
    let normalized = value.trim().to_lowercase().replace('ё', "е");
    let name = normalized.trim_start_matches("р-н.").trim_start_matches("р-н").trim()
        .trim_end_matches("муниципальный округ").trim_end_matches("городской округ")
        .trim_end_matches("муниципальный район").trim_end_matches("район").trim();
    DISTRICTS.iter().position(|&(_, district, center)| {
        district.to_lowercase().replace('ё', "е") == name || center.replace('ё', "е") == name
    })
}

fn district_by_address(address: &str) -> Option<usize> {
    address.split(',').find_map(|part| {
        let part = part.trim().to_lowercase();
        let locality = ["г.", "г ", "город ", "пгт ", "пгт.", "п.", "посёлок ", "поселок "]
            .iter().find_map(|prefix| part.strip_prefix(prefix)).unwrap_or(&part);
        district_by_name(locality)
    })
}

fn district(house_code: &str, territory: &str, code: &str, address: &str) -> Option<usize> {
    district_by_address(address)
        .or_else(|| district_by_name(territory))
        .or_else(|| district_by_code(house_code))
        .or_else(|| district_by_code(code))
        .or_else(|| district_by_name(code))
}

fn district_label(prefix: &str, name: &str) -> String {
    match prefix {
        "27701" => "Калининград".into(),
        code if code.starts_with("275") => format!("{name} муниципальный округ"),
        _ => format!("{name} городской округ"),
    }
}

pub async fn stats(State(app): State<AppState>) -> ApiResult<Json<DepartmentStats>> {
    let mut db = app.pool.get().await?;
    let tx = db.build_transaction().read_only(true).isolation_level(tokio_postgres::IsolationLevel::RepeatableRead).start().await?;
    let district_rows = tx.query(
        "select coalesce(h.municipality, '') as house_code, coalesce(h.territory, '') as territory,
                coalesce(a.municipality, '') as code, coalesce(a.address, h.address, '') as address,
                count(*) as total, count(*) filter(where a.is_open) as open
           from appeals a left join houses h on h.id=a.house_id group by 1,2,3,4",
        &[],
    ).await?;
    let rows = tx.query(
        "select 'company' as kind, coalesce(c.name, 'УК не определена') as name,
                c.inn, count(a.id) as total, count(a.id) filter(where a.is_open) as open
           from appeals a left join houses h on h.id=a.house_id
           left join companies c on c.inn=h.uk_inn group by c.inn,c.name
         union all
         select 'inspector', coalesce(i.name, 'Без исполнителя'), null::text, count(a.id),
                count(a.id) filter(where a.is_open)
           from inspectors i full join appeals a on a.assignee=i.id group by i.id,i.name
         order by kind,total desc,name",
        &[],
    ).await?;
    tx.commit().await?;
    let mut counts = [(0i64, 0i64); DISTRICTS.len() + 1];
    for row in district_rows {
        let index = district(row.try_get("house_code")?, row.try_get("territory")?,
            row.try_get("code")?, row.try_get("address")?).unwrap_or(DISTRICTS.len());
        counts[index].0 += row.try_get::<_, i64>("total")?;
        counts[index].1 += row.try_get::<_, i64>("open")?;
    }
    let mut districts: Vec<_> = DISTRICTS.iter().zip(counts).map(|(&(prefix, name, _), (total, open))| {
        DepartmentRow { name: district_label(prefix, name), company_inn: None, total, open, closed: total - open }
    }).collect();
    districts.sort_by_key(|row| Reverse(row.total));
    let (total, open) = counts[DISTRICTS.len()];
    if total > 0 {
        districts.push(DepartmentRow {
            name: "Округ не определён".into(), company_inn: None, total, open, closed: total - open,
        });
    }
    let mut stats = DepartmentStats { districts, companies: Vec::new(), inspectors: Vec::new() };
    for row in rows {
        let total: i64 = row.try_get("total")?;
        let open: i64 = row.try_get("open")?;
        let row_data = DepartmentRow {
            name: row.try_get("name")?,
            company_inn: row.try_get("inn")?,
            total,
            open,
            closed: total - open,
        };
        match row.try_get::<_, &str>("kind")? {
            "company" => stats.companies.push(row_data),
            _ => stats.inspectors.push(row_data),
        }
    }
    Ok(Json(stats))
}

#[derive(Deserialize)]
pub struct AppealQuery {
    page: Option<u32>,
    open: Option<bool>,
}

pub async fn appeals(State(app): State<AppState>, Query(query): Query<AppealQuery>) -> ApiResult<Json<DepartmentAppeals>> {
    const SIZE: i64 = 50;
    let db = app.pool.get().await?;
    let offset = i64::from(query.page.unwrap_or(0)) * SIZE;
    let rows = db.query(
        "select a.id,a.received,a.address,a.problem_code,a.subsubject,a.is_open,i.name
         from appeals a left join inspectors i on i.id=a.assignee
         where ($1::bool is null or a.is_open=$1)
         order by a.received desc,a.id desc limit $2 offset $3",
        &[&query.open, &(SIZE + 1), &offset],
    ).await?;
    let more = rows.len() > SIZE as usize;
    let items = rows.into_iter().take(SIZE as usize).map(|row| {
        Ok(DepartmentAppeal {
            id: row.try_get("id")?,
            received: row.try_get("received")?,
            problem: app.problem_label(row.try_get("problem_code")?, row.try_get("subsubject")?),
            address: row.try_get("address")?,
            inspector: row.try_get("name")?,
            open: row.try_get("is_open")?,
        })
    }).collect::<ApiResult<_>>()?;
    Ok(Json(DepartmentAppeals { items, more }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_official_and_historical_codes() {
        assert_eq!(district_by_code("27 507 000"), district_by_code("27707000"));
        assert_eq!(district_by_code("27507000136"), district_by_name("Гурьевский"));
        assert_eq!(district_by_code("27701000001"), district_by_name("Калининград"));
        assert_eq!(district_by_code("27500000"), None);
        assert_eq!(district_by_code("99999999"), None);
    }

    #[test]
    fn uses_explicit_locality_but_does_not_match_street_names() {
        assert_eq!(district("27701000", "", "27701000", "г. Светлогорск, ул. Садовая"),
            district_by_name("Светлогорский городской округ"));
        assert_eq!(district("", "", "", "р-н. Озерский, п. Новостроево, ул. Садовая"),
            district_by_code("27516000"));
        assert_eq!(district("", "", "", "ул. Гурьевская, д. 2"), None);
    }
}
