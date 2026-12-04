//! Нормализация адресов: одна и та же функция для обращений, реестра дел и справочника домов.

use std::fmt;
use std::sync::LazyLock;

use regex::RegexSet;
use serde::{Deserialize, Serialize};

use crate::pycompat::{PyRegex, collapse_ws, int, lower_e, rx, split_ws, strip, translate};

pub const STREET_TYPES: &str = "ул|улица|пр-кт|пр-т|просп|проспект|пер|переулок|б-р|бульвар|пл|площадь|наб|набережная|\
                                ш|шоссе|проезд|пр-д|мкр|микрорайон|туп|тупик|аллея|кв-л|квартал|тер|снт";

static STREET_TYPE_WORD: LazyLock<PyRegex> =
    LazyLock::new(|| rx(&format!(r"\b(?:{STREET_TYPES})\b\.?")));
static SINGLE_LETTER: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\b[а-я]\b"));

/// «ул. Ю.Гагарина» -> «гагарина», «пр-кт Мира» -> «мира».
pub fn norm_street(s: &str) -> String {
    let s = lower_e(s).replace(['«', '»', '"', '\''], " ");
    let s = STREET_TYPE_WORD.sub(&s, " ").replace(['.', ','], " ");
    let s = SINGLE_LETTER.sub(&s, " "); // одиночные буквы: инициалы
    strip(&collapse_ws(&s)).to_string()
}

const TYPE_CANON: [(&str, &str); 9] = [
    ("пр-кт|пр-т|просп|проспект", "проспект"),
    ("пер|переулок", "переулок"),
    ("б-р|бульвар", "бульвар"),
    ("пл|площадь", "площадь"),
    ("наб|набережная", "набережная"),
    ("ш|шоссе", "шоссе"),
    ("проезд|пр-д", "проезд"),
    ("туп|тупик", "тупик"),
    ("мкр|микрорайон", "микрорайон"),
];

static TYPE_SET: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new(
        TYPE_CANON
            .iter()
            .map(|(pat, _)| translate(&format!(r"(?:^|[\s,])(?:{pat})(?:\.|\s|$)")).source),
    )
    .expect("шаблоны типов улиц")
});

/// «пр-кт Мира» -> «проспект», «ул. Мира» -> «улица»: в Калининграде есть и то и другое.
pub fn street_type(s: &str) -> &'static str {
    let s = s.to_lowercase();
    TYPE_SET
        .matches(&s)
        .iter()
        .next()
        .map_or("улица", |i| TYPE_CANON[i].1)
}

/// Запасной ключ: последнее слово улицы («юрия гагарина» и «гагарина» совпадут).
pub fn street_key(s: &str) -> String {
    split_ws(&norm_street(s))
        .next_back()
        .unwrap_or("")
        .to_string()
}

/// Номер дома после [`norm_house`]: первый номер, последний номер, суффикс (литера, корпус, строение).
///
/// В JSON это массив из трёх значений, как кортеж в Python: `[37, 37, "а"]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "(u64, u64, String)", into = "(u64, u64, String)")]
pub struct House {
    pub first: u64,
    pub last: u64,
    pub suffix: String,
}

impl From<(u64, u64, String)> for House {
    fn from((first, last, suffix): (u64, u64, String)) -> Self {
        House {
            first,
            last,
            suffix,
        }
    }
}

impl From<House> for (u64, u64, String) {
    fn from(h: House) -> Self {
        (h.first, h.last, h.suffix)
    }
}

static HOUSE_TAIL: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"[,\s]+(?:кв|квартира|оф|офис|пом|помещение|под|подъезд)\b\.?.*(\n?)$"));
static HOUSE_WORD: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\b(?:д|дом)\b\.?"));
static HOUSE_LITERA: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\bлит(?:ера|ер)?\b\.?\s*"));
static HOUSE_KORPUS: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\b(?:к|корп|корпус)\b\.?\s*"));
static HOUSE_STROENIE: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\b(?:стр|строение)\b\.?\s*"));
static HOUSE_SPACES: LazyLock<PyRegex> = LazyLock::new(|| rx(r"[\s,]"));
static HOUSE_NUMBER: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"^_*(\d+)([а-я]?)(?:[-–/](\d+)([а-я]?))?(.*)$"));

/// «д. 37А» -> (37, 37, 'а'); «10-14» -> (10, 14, ''); «2, к. 1» -> (2, 2, 'к1').
///
/// Возвращает первый номер, последний номер и суффикс или `None`. Номер, который не помещается в `u64`
/// (20 цифр и больше), — тоже `None`: Python вернул бы длинное целое, но домов с такими номерами нет.
pub fn norm_house(s: &str) -> Option<House> {
    let s = lower_e(s);
    // «90, кв. 32» -> «90». Группа шаблона — перевод строки в самом конце: Python его не трогает
    let s = HOUSE_TAIL.sub_group1(&s);
    let s = HOUSE_WORD.sub(&s, " ").replace(['№', 'n'], " ");
    let s = HOUSE_LITERA.sub(&s, "");
    let s = HOUSE_KORPUS.sub(&s, "к");
    let s = HOUSE_STROENIE.sub(&s, "с");
    let s = HOUSE_SPACES.sub(&s, "");
    let [first, letter, range_end, _, rest] = HOUSE_NUMBER.groups(&s)?;
    let first = int(first)?;
    let last = match int(range_end) {
        Some(last) if last >= first && last - first <= 60 => last,
        _ => first, // «12/3» — это не диапазон
    };
    // для диапазона литеры концов не сравниваем
    let suffix = if range_end.is_empty() {
        format!("{letter}{rest}")
    } else {
        String::new()
    };
    Some(House {
        first,
        last,
        suffix,
    })
}

/// Насколько номер из обращения подходит к номеру из справочника. В JSON — «точное» или «диапазон».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HouseFit {
    /// Номера совпали.
    #[serde(rename = "точное")]
    Exact,
    /// Дом записан диапазоном, номер лежит внутри и стоит на той же стороне улицы.
    #[serde(rename = "диапазон")]
    Range,
}

impl HouseFit {
    pub fn as_str(self) -> &'static str {
        match self {
            HouseFit::Exact => "точное",
            HouseFit::Range => "диапазон",
        }
    }
}

impl fmt::Display for HouseFit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Тот ли это дом: номер из обращения против номера из справочника (оба после [`norm_house`]).
///
/// «точное» — номера совпали. «диапазон» — дом записан диапазоном («52-62»), а номер без литеры
/// лежит внутри и стоит на той же стороне улицы. `None` — это разные дома: «59А» не входит в «52-62»,
/// «55» тоже (нечётная сторона), «46Б» не равен «46».
pub fn house_fits(asked: Option<&House>, known: Option<&House>) -> Option<HouseFit> {
    let (asked, known) = (asked?, known?);
    if asked == known {
        return Some(HouseFit::Exact);
    }
    if !asked.suffix.is_empty()
        || !known.suffix.is_empty()
        || (asked.first == asked.last && known.first == known.last)
    {
        return None;
    }
    if asked.last < known.first || known.last < asked.first {
        return None;
    }
    // стороны улицы битами: 1 — чётная, 2 — нечётная
    let sides = |lo: u64, hi: u64| {
        if lo % 2 == hi % 2 {
            1u8 << (lo % 2)
        } else {
            0b11
        }
    };
    (sides(asked.first, asked.last) & sides(known.first, known.last) != 0)
        .then_some(HouseFit::Range)
}

// `$` в Python допускает перевод строки в самом конце текста, в `regex` — нет, отсюда `\n?`
static APPEAL_FORMAL: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(.*?),\s*д\.\s*(.+)\n?$"));
static APPEAL_BY_HAND: LazyLock<PyRegex> = LazyLock::new(|| {
    rx(
        r"(?i)^(.*?[а-яё.])[\s,]+(?:дом\s+)?(\d+\s*[а-яё]?(?:\s*[-–/]\s*\d+\s*[а-яё]?)?(?:[\s,]*(?:к|корп|корпус)\.?\s*\d+)?)\s*$",
    )
});

/// Адрес из обращений: «ул. Гайдара, д. 90» -> («ул. Гайдара», «90»).
pub fn split_appeal_address(addr: &str) -> (String, String) {
    // второй шаблон — набрано от руки: «Гайдара 90», «ул. Гайдара 90а к1»
    let Some([street, house]) = APPEAL_FORMAL
        .groups(addr)
        .or_else(|| APPEAL_BY_HAND.groups(strip(addr)))
    else {
        return (addr.to_string(), String::new());
    };
    // «г. Гурьевск, ул. Ленина» -> «ул. Ленина»: населённый пункт перед улицей в название не входит
    let street = street.rsplit(',').next().unwrap_or("");
    (strip(street).to_string(), house.to_string())
}

static REG_INDEX: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^\d{6}$"));
static REG_REGION: LazyLock<PyRegex> = LazyLock::new(|| rx(r"(?:^|\s)обл(?:\.|\s|$)|область"));
static REG_AREA: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(?:р-н|район)\b"));
static REG_CITY: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^(?:г|город)\b"));
static REG_SETTLEMENT: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"^(?:п|пос|поселок|посёлок|с|село|д|дер|пгт|х|ст)\b\.?\s+[А-ЯЁа-яё]"));
static REG_HOUSE_D: LazyLock<PyRegex> = LazyLock::new(|| rx(r"^д\.?\s*(?:дом\s*)?[№n]?\s*\d"));
static REG_HOUSE: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"^(?:д|дом)\b\.?\s*(?:дом\s*)?[№n]?\s*\d"));

/// Адрес из справочника: «обл. Калининградская, г. Калининград, ул. Гайдара, д. 90» ->
/// (город или район, населённый пункт, улица, дом).
pub fn split_registry_address(addr: &str) -> (String, String, String, String) {
    let (mut area, mut settlement, mut street) = ("", "", "");
    let mut house_parts: Vec<&str> = Vec::new();
    for p in addr.split(',').map(strip) {
        let pl = p.to_lowercase();
        if REG_INDEX.is_match(p) || REG_REGION.is_match(&pl) {
            continue; // индекс и область
        }
        if REG_AREA.is_match(&pl) {
            area = p;
        } else if street.is_empty()
            && (REG_CITY.is_match(&pl)
                || (REG_SETTLEMENT.is_match(p) && !REG_HOUSE_D.is_match(&pl)))
        {
            settlement = p; // город либо посёлок, село, деревня; «д. 5» — это дом, а не деревня
        } else if REG_HOUSE.is_match(&pl) || !house_parts.is_empty() {
            house_parts.push(p);
        } else {
            street = p;
        }
    }
    (
        area.to_string(),
        settlement.to_string(),
        street.to_string(),
        house_parts.join(", "),
    )
}

static KALININGRAD_CITY: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"^(?:г|город)\.?\s*калининград$"));

/// «236008, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143» -> «ул. А.Невского, д. 137-143».
///
/// Населённый пункт остаётся, если это не сам Калининград: «г. Багратионовск, ул. Багратиона, д. 8».
pub fn short_registry_address(addr: &str) -> String {
    let (_, mut settlement, street, house) = split_registry_address(addr);
    if house.is_empty() || (street.is_empty() && settlement.is_empty()) {
        return String::new();
    }
    if KALININGRAD_CITY.is_match(&strip(&settlement).to_lowercase()) {
        settlement.clear();
    }
    [settlement, street, house]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Часть названия города или района -> первое слово названия муниципалитета в обращениях.
pub const TERRITORY_STEMS: [(&str, &str); 23] = [
    ("гурьев", "Гурьевский"),
    ("зеленоградск", "Зеленоградский"),
    ("светлогорск", "Светлогорский"),
    ("пионерск", "Пионерский"),
    ("балтийск", "Балтийский"),
    ("гвардейск", "Гвардейский"),
    ("черняховск", "Черняховский"),
    ("багратионовск", "Багратионовский"),
    ("гусев", "Гусевский"),
    ("неман", "Неманский"),
    ("полесск", "Полесский"),
    ("правдинск", "Правдинский"),
    ("славск", "Славский"),
    ("озерск", "Озёрский"),
    ("ладушкин", "Ладушкинский"),
    ("мамонов", "Мамоновский"),
    ("нестеров", "Нестеровский"),
    ("краснознаменск", "Краснознаменский"),
    ("янтарн", "Янтарный"),
    ("советск", "Советский"),
    ("светлый", "Светловский"),
    ("светлов", "Светловский"),
    ("калининград", "Городской"),
];

static REGION_NAME: LazyLock<PyRegex> =
    LazyLock::new(|| rx(r"калининградск\w+\s+обл\w*\.?|обл\w*\.?\s+калининградск\w+"));
static SOVETSKY_PROSPEKT: LazyLock<PyRegex> = LazyLock::new(|| rx(r"\bсоветск\w+ (?:пр|просп)"));

/// По частям адреса («р-н. Гурьевский», «г. Гурьевск») возвращает территорию. Первая часть важнее.
/// Пустая строка — территория не найдена.
pub fn territory_of(parts: &[&str]) -> &'static str {
    for part in parts {
        let text = lower_e(part);
        let text = REGION_NAME.sub(&text, " ");
        // Советский проспект в Калининграде — не город Советск
        let text = SOVETSKY_PROSPEKT.sub(&text, " ");
        if let Some(&(_, name)) = TERRITORY_STEMS.iter().find(|(stem, _)| text.contains(stem)) {
            return name;
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(first: u64, last: u64, suffix: &str) -> Option<House> {
        Some(House {
            first,
            last,
            suffix: suffix.to_string(),
        })
    }

    /// Единственное известное отличие от Python: номер, который не помещается в `u64`.
    #[test]
    fn huge_house_numbers() {
        assert_eq!(
            norm_house("18446744073709551615"),
            house(u64::MAX, u64::MAX, "")
        );
        assert_eq!(norm_house("18446744073709551616"), None); // в Python — длинное целое
        // конец «диапазона» не помещается: как и в Python, это не диапазон
        assert_eq!(norm_house("5-18446744073709551616"), house(5, 5, ""));
    }

    #[test]
    fn trailing_newline_like_python() {
        assert_eq!(norm_house("5, кв. 7\n"), house(5, 5, ""));
        assert_eq!(norm_house("5, кв. 7\nподъезд 2"), house(5, 5, "кв.7"));
        assert_eq!(
            split_appeal_address("ул. Гайдара, д. 90\n"),
            ("ул. Гайдара".into(), "90".into())
        );
    }
}
