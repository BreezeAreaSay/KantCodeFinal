//! Привязка домов из обращений к справочнику домов и управляющих компаний (`scripts/match_houses.py`).
//!
//! На выходе по одной строке на адрес из обращений: код муниципалитета, адрес как в обращениях,
//! найденный дом справочника, ИНН и название УК, качество совпадения.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use inspector_domain::address::{
    House, HouseFit, house_fits, norm_house, norm_street, split_appeal_address,
    split_registry_address, street_key, street_type, territory_of,
};
use regex::Regex;

use crate::files::{Appeal, Table, field};
use crate::py::value_counts;
use crate::pycompat::strip;

/// Одно написание адреса в обращениях и дом справочника, к которому оно привязалось.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRow {
    pub municipality: String,
    pub address: String,
    /// Сколько обращений с таким адресом.
    pub appeals: usize,
    /// Пусто — дом в справочнике не найден.
    pub houseguid: String,
    pub registry_address: String,
    pub uk_inn: String,
    pub uk_name: String,
    /// «точное», «по диапазону», «…, УК одна», «неоднозначно» или «нет».
    pub quality: String,
}

/// Название территории муниципалитета: самое частое название органа в его обращениях.
pub fn territory_names<'a>(
    appeals: impl IntoIterator<Item = &'a Appeal>,
) -> HashMap<&'a str, &'a str> {
    let mut agencies: HashMap<&str, Vec<&str>> = HashMap::new();
    for a in appeals {
        if !a.mun.is_empty() && !strip(&a.agency).is_empty() {
            agencies.entry(&a.mun).or_default().push(&a.agency);
        }
    }
    agencies
        .into_iter()
        .map(|(mun, names)| (mun, value_counts(names)[0].0))
        .collect()
}

/// Первое слово названия территории: по нему адрес обращения сопоставляется с районом справочника.
pub fn territory_word(name: &str) -> &str {
    name.split(' ').next().unwrap_or("")
}

struct RefHouse<'a> {
    houseguid: &'a str,
    address: &'a str,
    uk_inn: &'a str,
    uk_name: &'a str,
    house: House,
    street_type: &'static str,
}

static HAS_HOUSE_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"д\. ?\d").expect("шаблон номера дома"));

/// `reference` — `data/reference/houses.csv`. Строки идут по порядку (муниципалитет, адрес), как в Python.
pub fn match_houses(reference: &Table, appeals: &[Appeal]) -> Result<Vec<MatchRow>> {
    let [guid, address, uk_inn, uk_name] =
        reference.cols(["houseguid", "address", "uk_inn", "uk_name"])?;
    let mut refs: Vec<RefHouse> = Vec::new();
    let mut by_typed: HashMap<(&str, String, &str), Vec<usize>> = HashMap::new();
    let mut by_street: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    let mut by_key: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    for row in &reference.rows {
        let (area, settlement, street, house) = split_registry_address(field(row, address));
        let terr = territory_of(&[&area, &settlement]);
        let Some(house) = norm_house(&house).filter(|_| !terr.is_empty()) else {
            continue;
        };
        let (name, kind) = (norm_street(&street), street_type(&street));
        let i = refs.len();
        refs.push(RefHouse {
            houseguid: field(row, guid),
            address: field(row, address),
            uk_inn: field(row, uk_inn),
            uk_name: field(row, uk_name),
            house,
            street_type: kind,
        });
        by_typed
            .entry((terr, name.clone(), kind))
            .or_default()
            .push(i);
        by_street.entry((terr, name)).or_default().push(i);
        by_key
            .entry((terr, street_key(&street)))
            .or_default()
            .push(i);
    }

    let with_house: Vec<&Appeal> = appeals
        .iter()
        .filter(|a| HAS_HOUSE_NUMBER.is_match(&a.address))
        .collect();
    // названия территорий здесь считаются только по обращениям с номером дома, как в match_houses.py
    let names = territory_names(with_house.iter().copied());
    // groupby(["mun", "address"]) в pandas отдаёт группы по возрастанию ключа; строки сравниваются по кодам символов
    let mut counts: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for a in &with_house {
        *counts.entry((&a.mun, &a.address)).or_default() += 1;
    }

    let mut rows = Vec::with_capacity(counts.len());
    for ((mun, addr), n) in counts {
        let terr = territory_word(names.get(mun).copied().unwrap_or(""));
        let (street, house) = split_appeal_address(addr);
        let mut row = MatchRow {
            municipality: mun.to_string(),
            address: addr.to_string(),
            appeals: n,
            houseguid: String::new(),
            registry_address: String::new(),
            uk_inn: String::new(),
            uk_name: String::new(),
            quality: "нет".into(),
        };
        if let Some(asked) = norm_house(&house).filter(|_| !terr.is_empty()) {
            let (name, kind) = (norm_street(&street), street_type(&street));
            // тип улицы важен: «пл. Победы» и «пр-кт Победы» — разные адреса. Без типа («ул.») ищем по названию.
            let mut cands: Vec<usize> = by_typed
                .get(&(terr, name.clone(), kind))
                .or_else(|| by_street.get(&(terr, name)).filter(|_| kind == "улица"))
                .cloned()
                .unwrap_or_default();
            if cands.is_empty() {
                cands = by_key
                    .get(&(terr, street_key(&street)))
                    .map(|list| {
                        let fits = |&&i: &&usize| kind == "улица" || refs[i].street_type == kind;
                        list.iter().filter(fits).copied().collect()
                    })
                    .unwrap_or_default();
            }
            let fit_as = |want: HouseFit| -> Vec<&RefHouse> {
                cands
                    .iter()
                    .map(|&i| &refs[i])
                    .filter(|c| house_fits(Some(&asked), Some(&c.house)) == Some(want))
                    .collect()
            };
            let found = [
                (fit_as(HouseFit::Exact), "точное"),
                (fit_as(HouseFit::Range), "по диапазону"),
            ]
            .into_iter()
            .find(|(found, _)| !found.is_empty());
            if let Some((found, label)) = found {
                let same =
                    |values: Vec<&str>| values.into_iter().collect::<HashSet<_>>().len() == 1;
                let pick = if same(found.iter().map(|c| c.houseguid).collect()) {
                    row.quality = label.to_string();
                    Some(found[0])
                } else if same(found.iter().map(|c| c.uk_inn).collect()) {
                    row.quality = format!("{label}, УК одна");
                    Some(found[0])
                } else {
                    row.quality = "неоднозначно".into();
                    None
                };
                if let Some(pick) = pick {
                    row.houseguid = pick.houseguid.to_string();
                    row.registry_address = pick.address.to_string();
                    row.uk_inn = pick.uk_inn.to_string();
                    row.uk_name = pick.uk_name.to_string();
                }
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Пишет таблицу привязки в CSV того же вида, что `match_houses.py`: для сверки и разбора.
pub fn write_csv(path: &Path, rows: &[MatchRow]) -> Result<()> {
    let wrap = || format!("не удалось записать {}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(wrap)?;
    }
    let mut out = csv::WriterBuilder::new()
        .terminator(csv::Terminator::Any(b'\n'))
        .from_path(path)
        .with_context(wrap)?;
    let header = [
        "municipality",
        "address",
        "appeals",
        "houseguid",
        "registry_address",
        "uk_inn",
        "uk_name",
        "match",
    ];
    out.write_record(header).with_context(wrap)?;
    for r in rows {
        let appeals = r.appeals.to_string();
        out.write_record([
            &r.municipality,
            &r.address,
            &appeals,
            &r.houseguid,
            &r.registry_address,
            &r.uk_inn,
            &r.uk_name,
            &r.quality,
        ])
        .with_context(wrap)?;
    }
    out.flush().with_context(wrap)
}

/// Сводка привязки одной строкой для итога загрузки.
pub fn summary(rows: &[MatchRow]) -> String {
    let found = rows.iter().filter(|r| !r.uk_inn.is_empty()).count();
    let percent = if rows.is_empty() {
        0
    } else {
        (found * 100 + rows.len() / 2) / rows.len()
    };
    format!(
        "адресов домов в обращениях {}, с найденной УК {found} ({percent}%)",
        rows.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    const CITY: &str = r#"Городской округ "Город Калининград""#;
    const DISTRICT: &str = "Гурьевский муниципальный округ";
    const HOUSES: &str = r#"houseguid,address,uk_inn,uk_name,since,source,records
g-1,"236000, Калининградская обл, г. Калининград, ул. Гайдара, д. 90",111,"ООО ""Первая""",2020-01-01,реестр,1
g-2,"236000, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143",222,"ООО ""Вторая""",2020-01-01,реестр,1
g-3,"236000, Калининградская обл, г. Калининград, пр-кт Победы, д. 5",111,"ООО ""Первая""",2020-01-01,реестр,1
g-4,"236000, Калининградская обл, г. Калининград, пл. Победы, д. 5",222,"ООО ""Вторая""",2020-01-01,реестр,1
g-5,"238300, Калининградская обл, р-н Гурьевский, г. Гурьевск, ул. Ленина, д. 7",333,"ООО ""Третья""",2020-01-01,реестр,1
g-6,"238300, Калининградская обл, р-н Гурьевский, г. Гурьевск, ул. Ленина, д. 7",333,"ООО ""Третья""",2020-01-01,реестр,1
g-7,"236000, Калининградская обл, г. Калининград, ул. Зелёная, д. 2-10",111,"ООО ""Первая""",2020-01-01,реестр,1
g-8,"236000, Калининградская обл, г. Калининград, ул. Зелёная, д. 8",444,"ООО ""Четвёртая""",2020-01-01,реестр,1
g-9,"236000, Калининградская обл, г. Калининград, ул. Юрия Гагарина, д. 1",111,"ООО ""Первая""",2020-01-01,реестр,1
g-10,"Москва, ул. Тверская, д. 1",555,"ООО ""Чужая""",2020-01-01,реестр,1
g-11,"236000, Калининградская обл, г. Калининград, ул. Тихая, д. 3",111,"ООО ""Первая""",2020-01-01,реестр,1
g-12,"236000, Калининградская обл, г. Калининград, ул. Тихая, д. 3",444,"ООО ""Четвёртая""",2020-01-01,реестр,1
"#;
    /// Что написал `scripts/match_houses.py` по тем же домам и обращениям.
    const EXPECTED: &str = r#"municipality,address,appeals,houseguid,registry_address,uk_inn,uk_name,match
,"ул. Гайдара, д. 90",1,,,,,нет
27701000,"пер. Гагарина, д. 1",1,,,,,нет
27701000,"пл. Победы, д. 5",1,g-4,"236000, Калининградская обл, г. Калининград, пл. Победы, д. 5",222,"ООО ""Вторая""",точное
27701000,"пр-кт Победы, д. 5",1,g-3,"236000, Калининградская обл, г. Калининград, пр-кт Победы, д. 5",111,"ООО ""Первая""",точное
27701000,"ул. ""Кавычки"", д. 1",1,,,,,нет
27701000,"ул. А.Невского, д. 140",1,,,,,нет
27701000,"ул. Александра Невского, д. 143",1,g-2,"236000, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143",222,"ООО ""Вторая""",по диапазону
27701000,"ул. Гагарина, д. 1",1,g-9,"236000, Калининградская обл, г. Калининград, ул. Юрия Гагарина, д. 1",111,"ООО ""Первая""",точное
27701000,"ул. Гайдара, д. 90",2,g-1,"236000, Калининградская обл, г. Калининград, ул. Гайдара, д. 90",111,"ООО ""Первая""",точное
27701000,"ул. Гайдара, д. 90, кв. 5",1,g-1,"236000, Калининградская обл, г. Калининград, ул. Гайдара, д. 90",111,"ООО ""Первая""",точное
27701000,"ул. Зеленая, д. 6",1,g-7,"236000, Калининградская обл, г. Калининград, ул. Зелёная, д. 2-10",111,"ООО ""Первая""",по диапазону
27701000,"ул. Зелёная, д. 6А",1,,,,,нет
27701000,"ул. Зелёная, д. 8",1,g-8,"236000, Калининградская обл, г. Калининград, ул. Зелёная, д. 8",444,"ООО ""Четвёртая""",точное
27701000,"ул. Неизвестная, д. 1",1,,,,,нет
27701000,"ул. Победы, д. 5",1,,,,,неоднозначно
27701000,"ул. Тихая, д. 3",1,,,,,неоднозначно
27707000,"ул. Ленина, д. 7",1,g-5,"238300, Калининградская обл, р-н Гурьевский, г. Гурьевск, ул. Ленина, д. 7",333,"ООО ""Третья""","точное, УК одна"
27707000,"ул. Ленина, д.7",1,g-5,"238300, Калининградская обл, р-н Гурьевский, г. Гурьевск, ул. Ленина, д. 7",333,"ООО ""Третья""","точное, УК одна"
27799000,"ул. Гайдара, д. 90",1,,,,,нет
"#;

    /// Выдуманные адреса на каждую ветку привязки; таблица сверяется с ответом Python байт в байт.
    #[test]
    fn matches_like_python() {
        // (муниципалитет, орган, адрес)
        let appeals = [
            ("27701000 ", CITY, "ул. Гайдара, д. 90"),
            ("27701000", CITY, "ул. Гайдара, д. 90"),
            ("27701000", "Администрация", "ул. Гайдара, д. 90, кв. 5"),
            ("27701000", CITY, "ул. Александра Невского, д. 143"),
            ("27701000", CITY, "ул. А.Невского, д. 140"),
            ("27701000", CITY, "пр-кт Победы, д. 5"),
            ("27701000", CITY, "пл. Победы, д. 5"),
            ("27701000", CITY, "ул. Победы, д. 5"),
            ("27707000", DISTRICT, "ул. Ленина, д. 7"),
            ("27707000", DISTRICT, "ул. Ленина, д.7"),
            ("27701000", CITY, "ул. Зелёная, д. 8"),
            ("27701000", CITY, "ул. Зеленая, д. 6"),
            ("27701000", CITY, "ул. Зелёная, д. 6А"),
            ("27701000", CITY, "ул. Гагарина, д. 1"),
            ("27701000", CITY, "пер. Гагарина, д. 1"),
            ("27701000", CITY, "ул. Тихая, д. 3"),
            ("27701000", CITY, "ул. Неизвестная, д. 1"),
            ("27701000", CITY, "без номера"),
            ("", CITY, "ул. Гайдара, д. 90"),
            ("27799000", "", "ул. Гайдара, д. 90"),
            ("27701000", CITY, r#"ул. "Кавычки", д. 1"#),
        ]
        .map(|(municipality, agency, address)| Appeal {
            subject: None,
            subsubject: None,
            mun: strip(municipality).to_string(),
            description: String::new(),
            answer: String::new(),
            received: NaiveDate::MIN,
            applicant: None,
            address: address.to_string(),
            agency: agency.to_string(),
        });
        let dir =
            std::env::temp_dir().join(format!("inspector-loader-matching-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("houses.csv"), HOUSES).unwrap();
        let rows = match_houses(&Table::read(&dir.join("houses.csv")).unwrap(), &appeals).unwrap();
        write_csv(&dir.join("nested/out.csv"), &rows).unwrap();
        let written = std::fs::read_to_string(dir.join("nested/out.csv")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(written, EXPECTED);
        assert_eq!(
            summary(&rows),
            "адресов домов в обращениях 19, с найденной УК 10 (53%)"
        );
    }
}
