//! Проверка ядра без базы: перенос tests/test_core.py.

use std::sync::LazyLock;

use chrono::NaiveDate;
use inspector_domain::address::{
    house_fits, norm_house, norm_street, short_registry_address, split_appeal_address, street_type,
    territory_of,
};
use inspector_domain::anonymize::{leaks, scrub};
use inspector_domain::letters::{CITIZEN_KINDS, CitizenKinds, uk_request};
use inspector_domain::priority::score;
use inspector_domain::route::best_order;
use inspector_domain::{CitizenKind, House, HouseFit, ProblemTypes, ScoreContext, Uk};

static T: LazyLock<ProblemTypes> =
    LazyLock::new(|| ProblemTypes::load_default().expect("config/problem_types.json"));

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("дата")
}

fn house(first: u64, last: u64, suffix: &str) -> Option<House> {
    Some(House {
        first,
        last,
        suffix: suffix.to_string(),
    })
}

#[test]
fn address() {
    assert_eq!(norm_street("ул. Ю.Гагарина"), "гагарина");
    assert_eq!(norm_street("ул. Ю. Гагарина"), "гагарина");
    assert_eq!(street_type("пр-кт Мира"), "проспект");
    assert_eq!(street_type("ул. Мира"), "улица");
    assert_eq!(norm_house("37А"), house(37, 37, "а"));
    assert_eq!(norm_house("10-14"), house(10, 14, ""));
    assert_eq!(norm_house("2, к. 1"), house(2, 2, "к1"));
    assert_eq!(
        territory_of(&["р-н. Гурьевский", "г. Гурьевск"]),
        "Гурьевский"
    );
    assert_eq!(
        territory_of(&["Советский проспект д. 196 Калининград"]),
        "Городской"
    );
}

#[test]
fn problem_types() {
    let cases = [
        ("течёт крыша в двух комнатах", "roof_leak"),
        ("нет отопления, батареи холодные", "no_heating"),
        ("Лифт не работает третий день", "lift"),
        ("в подвале прорвало трубу", "flood"),
        ("не чистят снег, наледь у подъезда", "snow_ice"),
        ("в подъезде не убирают уже месяц", "cleaning"),
        ("не могу дозвониться до диспетчера", "topic"),
    ];
    for (text, code) in cases {
        assert_eq!(T.classify(text, "Иное").code, code, "{text}");
    }
}

/// Слова эксперта: одна жалоба на текущую крышу важнее семи жалоб на грязь в подъезде.
#[test]
fn every_appeal_lands_in_one_of_thirteen_categories() {
    let labels: Vec<&str> = T.categories().iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Водоснабжение и водоотведение", "Отопление и горячая вода", "Электроснабжение", "Газоснабжение",
            "Содержание дома", "Лифты", "Санитария", "Отходы", "Двор и благоустройство", "Освещение",
            "Безопасность", "Начисления и платежи", "Управление домом",
        ]
    );
    // у каждого типа проблемы есть категория, и она из списка
    for t in T.types() {
        let category = T.category_of(Some(&t.code), None).unwrap_or_else(|| panic!("у типа «{}» нет категории", t.code));
        assert!(labels.contains(&category.label.as_str()));
    }
    let of = |code: Option<&str>, topic: Option<&str>| T.category_of(code, topic).map(|c| c.code.as_str());
    assert_eq!(of(Some("no_heating"), None), Some("heating"));
    assert_eq!(of(Some("flood"), Some("любая тема")), Some("water"));
    assert_eq!(of(Some("collapse"), None), Some("safety"));
    // обращение без своего типа: категорию подсказывает тема
    assert_eq!(of(Some("topic"), Some("Газопровод")), Some("gas"));
    assert_eq!(of(None, Some("Вывоз ТКО")), Some("waste"));
    assert_eq!(of(None, Some("Общее собрание собственников")), Some("management"));
    assert_eq!(of(None, Some("Теплоснабжение")), Some("heating"));
    // ничего не подошло — категории нет
    assert_eq!(of(None, Some("Другое")), None);
    assert_eq!(of(None, None), None);
}

#[test]
fn one_roof_beats_seven_dirty_entrances() {
    let today = day(2026, 11, 17);
    let roof = score(
        &T.classify("течёт крыша", ""),
        day(2026, 11, 16),
        today,
        &ScoreContext::default(),
        &T,
    );
    let six_more = ScoreContext {
        other_applicants: 6,
        ..Default::default()
    };
    let dirt = score(
        &T.classify("в подъезде грязь, не убирают", ""),
        day(2026, 11, 16),
        today,
        &six_more,
        &T,
    );
    assert!(roof.score > dirt.score);
}

#[test]
fn fresh_heating_beats_old_billing_question() {
    let today = day(2026, 11, 17);
    let heat = score(
        &T.classify("нет отопления", ""),
        today,
        today,
        &ScoreContext::default(),
        &T,
    );
    let bill = score(
        &T.classify("прошу сделать перерасчёт", ""),
        day(2026, 10, 20),
        today,
        &ScoreContext::default(),
        &T,
    );
    assert!(heat.score > bill.score);
}

#[test]
fn anonymize_and_letter() {
    let src = "Я, Петрова Анна Сергеевна, ул. Садовая, 7, кв. 12. Нет отопления. Телефон +7 (900) 111-22-33, \
               почта anna@example.ru, паспорт 2700 123456";
    let s = scrub(src);
    assert_eq!(s.apartment.as_deref(), Some("12"));
    assert!(leaks(&s.text, false).is_empty());
    for bad in ["Петрова", "900", "example.ru", "123456"] {
        assert!(!s.text.contains(bad), "{bad}");
    }
    let p = T.classify(&s.text, "");
    let uk = Uk {
        name: Some("ООО «Пример»".into()),
        email: None,
    };
    let letter = uk_request(
        &p,
        "ул. Садовая, д. 7",
        s.apartment.as_deref(),
        Some(&uk),
        day(2026, 11, 17),
        3,
        "",
    );
    assert!(letter.body.contains("кв. 12"));
    assert!(letter.check.is_empty());
    assert_eq!(letter.due_date, Some(day(2026, 11, 20)));
    assert_eq!(
        serde_json::to_value(&letter).expect("json")["due_date"],
        "2026-11-20"
    );
    let cleaning = uk_request(
        &T.classify("не убирают подъезд", ""),
        "ул. Садовая, д. 7",
        Some("12"),
        None,
        day(2026, 11, 17),
        3,
        "",
    );
    assert!(!cleaning.body.contains("кв."));
}

#[test]
fn route_returns_all_points() {
    let r = best_order(
        (54.71, 20.51),
        &[
            (54.72, 20.50),
            (54.70, 20.45),
            (54.74, 20.55),
            (54.71, 20.52),
        ],
    );
    let mut order = r.order.clone();
    order.sort_unstable();
    assert_eq!(order, [0, 1, 2, 3]);
    assert!(r.km > 0.0);
}

#[test]
fn house_fits_keeps_different_houses_apart() {
    let fits = |asked: &str, known: &str| {
        house_fits(norm_house(asked).as_ref(), norm_house(known).as_ref())
    };
    assert_eq!(fits("54", "52-62"), Some(HouseFit::Range));
    assert_eq!(fits("55", "52-62"), None); // нечётная сторона улицы
    assert_eq!(fits("59А", "52-62"), None); // дом с литерой — отдельный дом
    assert_eq!(fits("46Б", "46"), None);
    assert_eq!(fits("46", "46"), Some(HouseFit::Exact));
    assert_eq!(fits("57-59", "57-61"), Some(HouseFit::Range));
    assert_eq!(
        short_registry_address(
            "236008, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143"
        ),
        "ул. А.Невского, д. 137-143"
    );
    assert_eq!(
        short_registry_address(
            "238420, Калининградская обл, р-н. Багратионовский, г. Багратионовск, ул. Багратиона, д. 8"
        ),
        "г. Багратионовск, ул. Багратиона, д. 8"
    );
    assert_eq!(
        split_appeal_address("г. Багратионовск, ул. Багратиона, д. 8"),
        ("ул. Багратиона".into(), "8".into())
    );
    assert_eq!(
        split_appeal_address("Гайдара 90"),
        ("Гайдара".into(), "90".into())
    ); // адрес набран от руки
    assert_eq!(norm_house("90, кв. 32"), house(90, 90, "")); // квартира в номер дома не входит
}

// --- чего в Python-тестах не было: особенности переноса

/// Все шаблоны конфига должны работать на обычном `regex`, без просмотра вперёд и обратных ссылок.
#[test]
fn config_patterns_compile_on_plain_regex() {
    let mut patterns = 0;
    for t in T.types() {
        assert!(!t.patterns.is_empty(), "у типа {} нет шаблонов", t.code);
        for p in &t.patterns {
            regex::Regex::new(p).unwrap_or_else(|e| panic!("тип {}, шаблон {p:?}: {e}", t.code));
            patterns += 1;
        }
    }
    assert!(patterns > 50, "шаблонов в конфиге: {patterns}");
}

#[test]
fn config_is_loaded_from_path_and_from_str() {
    let path = ProblemTypes::default_path().expect("конфиг найден");
    let json = std::fs::read_to_string(&path).expect("конфиг читается");
    let from_str = ProblemTypes::from_str(&json).expect("из строки");
    let parsed: ProblemTypes = json.parse().expect("через FromStr");
    let from_path = ProblemTypes::from_path(&path).expect("из файла");
    assert_eq!(from_str.cfg(), from_path.cfg());
    assert_eq!(parsed.cfg(), from_path.cfg());
    assert_eq!(from_path.cfg().reply_days, 30);
    assert_eq!(from_path.cfg().uk_answer_days, 3);
    assert_eq!(from_path.weights().severity[&3], 60);
    assert_eq!(from_path.severity_label(2), "нет услуги");
    assert_eq!(from_path.types().len(), 16);
    assert_eq!(
        from_path.by_code("lift").map(|t| t.label.as_str()),
        Some("Не работает лифт")
    );
    assert!(from_path.by_code("topic").is_none());
}

#[test]
fn broken_config_is_an_error_not_a_panic() {
    assert!(ProblemTypes::from_str("{").is_err());
    assert!(ProblemTypes::from_path("нет/такого/файла.json").is_err());
    let json = std::fs::read_to_string(ProblemTypes::default_path().expect("конфиг найден"))
        .expect("конфиг читается");
    // просмотр вперёд обычный `regex` не умеет — это ошибка загрузки с кодом типа
    let lookahead = json.replace("пахнет газом", "пахнет(?= газом)");
    let err = ProblemTypes::from_str(&lookahead).expect_err("шаблон с просмотром вперёд");
    assert!(err.to_string().contains("gas"), "{err}");
    // тяжесть, для которой нет подписи и веса
    let mut cfg: serde_json::Value = serde_json::from_str(&json).expect("json");
    cfg["types"][0]["severity"] = 7.into();
    let err = ProblemTypes::from_str(&cfg.to_string()).expect_err("тяжесть 7");
    assert!(err.to_string().contains("тяжесть 7"), "{err}");
}

/// Ключи JSON — те же, что отдавал Python.
#[test]
fn json_keys_are_python_keys() {
    let today = day(2026, 11, 17);
    let p = T.classify("нет отопления, кв. 5", "");
    let json = serde_json::to_string(&p).expect("json");
    let keys = [
        "code",
        "label",
        "severity",
        "severity_in_season",
        "season",
        "perishable",
        "norm_days",
        "norm_verified",
        "norm_text",
        "norm_source",
        "apartment",
        "matched_by",
        "matched_fragment",
        "request",
    ];
    let places: Vec<usize> = keys
        .iter()
        .map(|k| {
            json.find(&format!("\"{k}\":"))
                .unwrap_or_else(|| panic!("нет ключа {k}"))
        })
        .collect();
    assert!(places.is_sorted(), "порядок ключей: {json}");
    let s =
        serde_json::to_value(score(&p, today, today, &ScoreContext::default(), &T)).expect("json");
    assert_eq!(s["severity_label"], "авария или угроза жизни");
    assert_eq!(s["reasons"][0]["code"], "severity");
    assert_eq!(s["norm_overdue_days"], serde_json::Value::Null);
    let found =
        serde_json::to_string(&scrub("Иванов И.И., тел. 8 900 111 22 33").found).expect("json");
    assert_eq!(found, r#"{"телефон":1,"фио":1}"#);
    assert_eq!(
        serde_json::to_string(&norm_house("10-14")).expect("json"),
        r#"[10,14,""]"#
    );
    assert_eq!(
        serde_json::to_string(&HouseFit::Range).expect("json"),
        r#""диапазон""#
    );
    let kinds = serde_json::to_string(&CitizenKinds).expect("json");
    assert!(
        kinds.starts_with(
            r#"{"uk_letter_sent":"В управляющую компанию направлено письмо","knm_planned":"#
        ),
        "{kinds}"
    );
    for (kind, (code, title)) in CitizenKind::ALL.into_iter().zip(CITIZEN_KINDS) {
        assert_eq!((kind.as_str(), kind.title()), (code, title));
        assert_eq!(code.parse::<CitizenKind>(), Ok(kind));
    }
    assert!("other".parse::<CitizenKind>().is_err());
}
