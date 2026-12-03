//! Сверка с Python на «золотых» наборах. Ответы собраны прежней версией на Python (из проекта удалена).

mod common;

use std::path::{Path, PathBuf};

/// Файлы маленького набора: по одному на функцию и пять со случайными строками (`*.fuzz`).
const SMALL_FILES: [&str; 27] = [
    "add_workdays",
    "address_noise.fuzz",
    "appeal_address.fuzz",
    "best_order",
    "citizen_answer",
    "classify",
    "classify_brief.fuzz",
    "describe",
    "extract_apartment",
    "house_fits",
    "in_season",
    "info_letter",
    "km_bits",
    "leaks",
    "norm_house",
    "norm_street",
    "registry_address.fuzz",
    "score",
    "scrub",
    "short_registry_address",
    "split_appeal_address",
    "split_registry_address",
    "street_key",
    "street_type",
    "territory_of",
    "text_checks.fuzz",
    "uk_request",
];

/// Выдуманные входы, набор лежит в git.
#[test]
fn small_set_matches_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden");
    let tallies = common::check_dir(&dir);
    for name in SMALL_FILES {
        let tally = tallies
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("в наборе нет файла {name}.jsonl"));
        assert!(
            tally.cases >= 40,
            "{name}: случаев {}, нужно хотя бы 40",
            tally.cases
        );
    }
    common::report("маленький набор", &tallies);
}

/// Настоящие обращения, справочники и 40 тысяч случайных строк: `data/derived/golden/` (или папка из `GOLDEN_BIG_DIR`).
/// В git набора нет — тексты обращений распространять нельзя; без него тест молча проходит.
/// С `--release` сверка идёт секунды, в отладочной сборке — около полуминуты.
#[test]
fn big_set_matches_python() {
    let dir = std::env::var_os("GOLDEN_BIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            common::workspace_root()
                .join("data")
                .join("derived")
                .join("golden")
        });
    if !dir.is_dir() {
        return;
    }
    common::report("большой набор", &common::check_dir(&dir));
}
