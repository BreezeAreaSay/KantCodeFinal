//! Округа Калининградской области: коды ОКТМО, население, округ обращения и раздача округов инспекторам.
//!
//! Один справочник на всех: карта кабинета администратора, закрепление инспекторов, раздача новых обращений
//! и перераздача открытых определяют округ одинаково.

/// Первые пять знаков ОКТМО, наименование округа, его центр и население.
/// Коды: Росстат, <https://rosstat.gov.ru/storage/mediabank/pr_9-16012025.pdf#page=23>.
/// Население на 1 января 2025 года: Росстат, «Численность постоянного населения Российской Федерации
/// по муниципальным образованиям»; сведены в статье Википедии «Административно-территориальное деление
/// Калининградской области».
pub const DISTRICTS: [(&str, &str, &str, i64); 22] = [
    ("27701", "Городской", "калининград", 488690),
    ("27503", "Багратионовский", "багратионовск", 33108),
    ("27705", "Балтийский", "балтийск", 29432),
    ("27506", "Гвардейский", "гвардейск", 28792),
    ("27507", "Гурьевский", "гурьевск", 112558),
    ("27709", "Гусевский", "гусев", 37175),
    ("27510", "Зеленоградский", "зеленоградск", 39621),
    ("27513", "Краснознаменский", "краснознаменск", 10663),
    ("27711", "Ладушкинский", "ладушкин", 3701),
    ("27712", "Мамоновский", "мамоново", 8391),
    ("27514", "Неманский", "неман", 15035),
    ("27515", "Нестеровский", "нестеров", 11437),
    ("27516", "Озёрский", "озёрск", 12379),
    ("27717", "Пионерский", "пионерский", 12649),
    ("27518", "Полесский", "полесск", 16806),
    ("27519", "Правдинский", "правдинск", 17931),
    ("27725", "Светловский", "светлый", 27350),
    ("27734", "Светлогорский", "светлогорск", 21354),
    ("27527", "Славский", "славск", 15401),
    ("27730", "Советский", "советск", 38270),
    ("27539", "Черняховский", "черняховск", 44963),
    ("27740", "Янтарный", "янтарный", 7198),
];

/// Калининград: самый большой округ, обращений в нём больше, чем во всех остальных вместе.
pub const CITY: &str = "27701";

/// Порядок обхода округов: каждый следующий граничит с предыдущим (границы сверены по контурам карты), кроме
/// двух коротких переходов — Пионерский → Гурьевский и Ладушкинский → Мамоновский: это тупики побережья и юго-запада,
/// из которых иначе не выйти. Любой отрезок цепочки — компактный район.
const CHAIN: [&str; 22] = [
    "27701", // Калининград
    "27725", // Светловский
    "27705", // Балтийский
    "27510", // Зеленоградский
    "27740", // Янтарный
    "27734", // Светлогорский
    "27717", // Пионерский
    "27507", // Гурьевский
    "27711", // Ладушкинский
    "27712", // Мамоновский
    "27503", // Багратионовский
    "27506", // Гвардейский
    "27519", // Правдинский
    "27516", // Озёрский
    "27515", // Нестеровский
    "27513", // Краснознаменский
    "27709", // Гусевский
    "27514", // Неманский
    "27730", // Советский
    "27527", // Славский
    "27518", // Полесский
    "27539", // Черняховский
];

/// Место округа в цепочке соседей: по нему список округов специалиста читается «по пути».
pub fn chain_order(code: &str) -> usize {
    CHAIN.iter().position(|c| *c == code).unwrap_or(CHAIN.len())
}

/// Номер округа в [`DISTRICTS`] по коду: пять знаков ОКТМО или «27701».
pub fn index_of(code: &str) -> Option<usize> {
    DISTRICTS.iter().position(|d| d.0 == code)
}

/// Округ по коду ОКТМО муниципалитета или населённого пункта: 8 или 11 знаков, пробелы не мешают.
pub fn by_code(value: &str) -> Option<usize> {
    let code: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    if !matches!(code.len(), 8 | 11) || !code.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let prefix = &code[..5];
    DISTRICTS.iter().position(|&(current, _, _, _)| {
        current == prefix
            // При преобразовании городского или муниципального района в округ
            // менялся тип в третьем разряде, номер муниципалитета сохранялся.
            || (current.starts_with("275") && matches!(&prefix[..3], "276" | "277")
                && current[3..] == prefix[3..])
    })
}

/// Округ по названию: «Озерский район», «р-н. Гурьевский», «Светлогорск».
pub fn by_name(value: &str) -> Option<usize> {
    let normalized = value.trim().to_lowercase().replace('ё', "е");
    let name = normalized.trim_start_matches("р-н.").trim_start_matches("р-н").trim()
        .trim_end_matches("муниципальный округ").trim_end_matches("городской округ")
        .trim_end_matches("муниципальный район").trim_end_matches("район").trim();
    DISTRICTS.iter().position(|&(_, district, center, _)| {
        district.to_lowercase().replace('ё', "е") == name || center.replace('ё', "е") == name
    })
}

/// Округ по населённому пункту в адресе: «г. Светлогорск, ул. Садовая». Название улицы округом не считается.
pub fn by_address(address: &str) -> Option<usize> {
    address.split(',').find_map(|part| {
        let part = part.trim().to_lowercase();
        let locality = ["г.", "г ", "город ", "пгт ", "пгт.", "п.", "посёлок ", "поселок "]
            .iter().find_map(|prefix| part.strip_prefix(prefix)).unwrap_or(&part);
        by_name(locality)
    })
}

/// Округ обращения: по адресу, затем по территории дома, затем по кодам ОКТМО дома и обращения.
pub fn locate(house_code: &str, territory: &str, code: &str, address: &str) -> Option<usize> {
    by_address(address)
        .or_else(|| by_name(territory))
        .or_else(|| by_code(house_code))
        .or_else(|| by_code(code))
        .or_else(|| by_name(code))
}

/// «Калининград», «Гурьевский муниципальный округ», «Светловский городской округ».
pub fn label(prefix: &str, name: &str) -> String {
    match prefix {
        CITY => "Калининград".into(),
        code if code.starts_with("275") => format!("{name} муниципальный округ"),
        _ => format!("{name} городской округ"),
    }
}

/// Короткое название: «Калининград», «Гурьевский».
pub fn short_name(index: usize) -> String {
    let (code, name, _, _) = DISTRICTS[index];
    if code == CITY { "Калининград".into() } else { name.into() }
}

/// Кому какие округа достаются: для каждого из `inspectors` специалистов (по порядку) — коды его округов.
///
/// `open` — открытых обращений в каждом округе, по порядку [`DISTRICTS`]. Округа выстраиваются в цепочку соседей
/// и режутся на равные по числу обращений отрезки: первый отрезок первому специалисту и так далее. Большой
/// округ достаётся нескольким специалистам сразу (Калининград — почти двум третям), а малые соседи
/// сходятся к одному: у каждого специалиста свой район. Округ, лежащий на стыке двух отрезков, остаётся
/// за тем, кому достаётся большая его часть, и за вторым, если его доля заметна (четверть отрезка).
/// Округ без обращений занимает место как один случай: за ним всё равно кто-то должен быть закреплён.
///
/// `city` — сколько специалистов отдать Калининграду, если пропорция по обращениям не подходит (от 1 до `inspectors - 1`):
/// остальные округа делятся между оставшимися поровну по обращениям.
pub fn assign(open: &[i64; 22], inspectors: usize, city: Option<usize>) -> Vec<Vec<&'static str>> {
    if inspectors == 0 {
        return Vec::new();
    }
    let mut weights: Vec<f64> = CHAIN
        .iter()
        .map(|code| index_of(code).map_or(1.0, |i| open[i].max(1) as f64))
        .collect();
    if let Some(k) = city.filter(|&k| k >= 1 && k < inspectors) {
        let rest: f64 = weights.iter().skip(1).sum();
        weights[0] = rest / (inspectors - k) as f64 * k as f64;
    }
    let part = weights.iter().sum::<f64>() / inspectors as f64;
    let mut owners: Vec<Vec<&'static str>> = vec![Vec::new(); inspectors];
    // у отрезка специалиста `j` границы `j * part` и `(j + 1) * part`; перекрытие с округом — общая часть
    let overlap = |from: f64, to: f64, j: usize| (to.min((j + 1) as f64 * part) - from.max(j as f64 * part)).max(0.0);
    let mut start = 0.0;
    let mut best_for = vec![(0.0_f64, ""); inspectors];
    for (&code, &weight) in CHAIN.iter().zip(&weights) {
        let end = start + weight;
        let first = (start / part).floor() as usize;
        let last = (((end / part).ceil() as usize).max(first + 1) - 1).min(inspectors - 1);
        let touched: Vec<(usize, f64)> = (first.min(inspectors - 1)..=last).map(|j| (j, overlap(start, end, j))).collect();
        let top = touched.iter().fold(0.0_f64, |m, &(_, o)| m.max(o));
        let mut taken = false;
        for &(j, o) in &touched {
            if o > best_for[j].0 {
                best_for[j] = (o, code);
            }
            // главный по этому округу — первый из равных; остальные — только с заметной долей
            if (!taken && o >= top) || o >= part / 4.0 {
                owners[j].push(code);
                taken |= o >= top;
            }
        }
        start = end;
    }
    // на крайний случай: специалисту без округа достаётся тот, что занимает больше всего его отрезка
    for (j, list) in owners.iter_mut().enumerate() {
        if list.is_empty() && !best_for[j].1.is_empty() {
            list.push(best_for[j].1);
        }
    }
    owners
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_official_and_historical_codes() {
        assert_eq!(by_code("27 507 000"), by_code("27707000"));
        assert_eq!(by_code("27507000136"), by_name("Гурьевский"));
        assert_eq!(by_code("27701000001"), by_name("Калининград"));
        assert_eq!(by_code("27500000"), None);
        assert_eq!(by_code("99999999"), None);
    }

    #[test]
    fn uses_explicit_locality_but_does_not_match_street_names() {
        assert_eq!(locate("27701000", "", "27701000", "г. Светлогорск, ул. Садовая"), by_name("Светлогорский городской округ"));
        assert_eq!(locate("", "", "", "р-н. Озерский, п. Новостроево, ул. Садовая"), by_code("27516000"));
        assert_eq!(locate("", "", "", "ул. Гурьевская, д. 2"), None);
    }

    #[test]
    fn chain_lists_every_district_once() {
        let mut codes: Vec<&str> = CHAIN.to_vec();
        codes.sort_unstable();
        let mut known: Vec<&str> = DISTRICTS.iter().map(|d| d.0).collect();
        known.sort_unstable();
        assert_eq!(codes, known);
        assert_eq!(CHAIN[0], CITY);
    }

    /// Открытых по округам, как в демо: Калининград две трети, остальные поровну малыми долями.
    fn demo_open() -> [i64; 22] {
        let mut open = [0; 22];
        for (i, d) in DISTRICTS.iter().enumerate() {
            open[i] = match d.0 {
                CITY => 300,
                "27507" => 40,
                "27539" | "27518" | "27510" => 14,
                "27709" | "27730" | "27503" => 8,
                _ => 3,
            };
        }
        open
    }

    #[test]
    fn everyone_gets_a_district_and_every_district_gets_someone() {
        let open = demo_open();
        let owners = assign(&open, 20, None);
        assert_eq!(owners.len(), 20);
        assert!(owners.iter().all(|list| !list.is_empty()), "{owners:?}");
        for d in DISTRICTS {
            assert!(owners.iter().any(|list| list.contains(&d.0)), "{} никому", d.1);
        }
    }

    #[test]
    fn city_gets_its_share_and_the_rest_are_grouped_by_neighbourhood() {
        let owners = assign(&demo_open(), 20, None);
        let city: Vec<usize> = (0..20).filter(|&j| owners[j].contains(&CITY)).collect();
        // 300 из 450 обращений — две трети из двадцати: 13–14 человек, первыми по номерам
        assert!((13..=14).contains(&city.len()), "{city:?}");
        assert_eq!(city, (0..city.len()).collect::<Vec<_>>());
        // у каждого из остальных несколько округов подряд по цепочке, а Калининграда нет, кроме стыка
        for list in owners.iter().skip(city.len()) {
            assert!(!list.contains(&CITY));
        }
    }

    /// Открытых по округам в демо-данных (17.11.2026): Калининград — три четверти.
    fn real_open() -> [i64; 22] {
        let by_code = [
            ("27701", 324), ("27503", 5), ("27705", 13), ("27506", 4), ("27507", 24), ("27510", 14), ("27514", 2), ("27515", 1),
            ("27717", 8), ("27519", 4), ("27725", 3), ("27734", 4), ("27527", 1), ("27730", 8), ("27539", 5), ("27740", 1),
        ];
        let mut open = [0; 22];
        for (code, n) in by_code {
            open[index_of(code).unwrap()] = n;
        }
        open
    }

    #[test]
    fn city_gets_sixteen_inspectors_at_the_real_share() {
        // решение владельца: по доле обращений Калининграду достаётся 16 из 20 (15 целиком и один с соседями)
        let owners = assign(&real_open(), 20, None);
        let city = owners.iter().filter(|list| list.contains(&CITY)).count();
        assert!((15..=16).contains(&city), "{city}: {owners:?}");
        assert!(owners.iter().all(|list| !list.is_empty()));
        // ровно 13 — только вручную
        let manual = assign(&real_open(), 20, Some(13));
        assert_eq!(manual.iter().filter(|list| list.contains(&CITY)).count(), 13 + usize::from(manual[13].contains(&CITY)));
    }

    #[test]
    fn city_share_can_be_set_by_hand() {
        for k in [1, 5, 13, 19] {
            let owners = assign(&demo_open(), 20, Some(k));
            let city = owners.iter().filter(|list| list.contains(&CITY)).count();
            // Калининград у k специалистов; ещё один может делить с ним стык
            assert!((k..=k + 1).contains(&city), "{k}: {city}");
            assert!(owners.iter().all(|list| !list.is_empty()));
        }
        // нелепое число — как без него
        assert_eq!(assign(&demo_open(), 20, Some(0)), assign(&demo_open(), 20, None));
        assert_eq!(assign(&demo_open(), 20, Some(20)), assign(&demo_open(), 20, None));
    }

    #[test]
    fn works_for_few_inspectors_and_for_none() {
        assert!(assign(&demo_open(), 0, None).is_empty());
        let one = assign(&demo_open(), 1, None);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].len(), 22);
        // больше специалистов, чем округов: у каждого всё равно есть округ
        let many = assign(&demo_open(), 40, None);
        assert!(many.iter().all(|list| !list.is_empty()));
    }
}
