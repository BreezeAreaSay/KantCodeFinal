//! Общее для всех ответов: номера, тяжесть, статусы двух дорожек, причины приоритета, счётчики.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Номер обращения.
pub type AppealId = i64;
/// Номер дома в базе.
pub type HouseId = i64;
/// Номер специалиста (инспектора).
pub type InspectorId = i32;

/// Строка не подошла ни к одному значению перечисления.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownValue {
    /// Имя перечисления.
    pub what: &'static str,
    /// Что пришло.
    pub value: String,
}

impl fmt::Display for UnknownValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "неизвестное значение «{}» для {}", self.value, self.what)
    }
}

impl std::error::Error for UnknownValue {}

/// Тяжесть проблемы: от 0 (справочный вопрос) до 3 (авария или угроза жизни). В JSON — число.
///
/// Подписи к тяжести сервер отдаёт в `severity_labels` ответа `/api/meta` и в `severity_label` рядом с числом.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Severity(pub u8);

impl Severity {
    /// Наибольшая тяжесть: авария или угроза жизни.
    pub const MAX: Severity = Severity(3);

    /// Число от 0 до 3.
    pub const fn get(self) -> u8 {
        self.0
    }

    /// «Срочное» в счётчике `urgent` и в фильтре очереди: тяжесть 2 и 3.
    pub const fn is_urgent(self) -> bool {
        self.0 >= 2
    }
}

impl From<u8> for Severity {
    fn from(value: u8) -> Self {
        Severity(value)
    }
}

impl From<Severity> for u8 {
    fn from(value: Severity) -> Self {
        value.0
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

wire_enum! {
    label;
    /// Статус дорожки управляющей компании: что с запросом в УК по обращению.
    pub enum UkStatus {
        /// В УК ничего не отправляли.
        NoRequest = "нет запроса",
        /// Отправлено информационное письмо: ответа на него не ждут.
        LetterSent = "письмо направлено",
        /// Отправлен запрос, срок ответа ещё не вышел.
        Waiting = "ждём ответ",
        /// Запрос отправлен, срок ответа прошёл.
        Overdue = "ответа нет, срок вышел",
        /// УК ответила, что нарушение устранено.
        Fixed = "устранено",
        /// УК ответила, что нарушение не устранено.
        NotFixed = "не устранено",
    }
}

wire_enum! {
    label;
    /// Статус дорожки заявителя: что ему уже ответили.
    pub enum CitizenStatus {
        /// Заявителю ещё не отвечали.
        NoAnswer = "нет ответа",
        /// Отправлен промежуточный ответ.
        Interim = "промежуточный ответ",
        /// Отправлен итоговый ответ.
        Final = "итоговый ответ",
    }
}

wire_enum! {
    label;
    /// Где обращение на цепочке «контрольное мероприятие → предписание → проверка исполнения». Пока мероприятия
    /// не было, цепочки нет.
    #[derive(Default)]
    pub enum ChainStatus {
        /// Контрольного мероприятия с итогом ещё не было.
        #[default]
        NoChain = "нет",
        /// Контрольное мероприятие проведено, нарушений не выявлено: осталось ответить заявителю.
        NoViolation = "нарушений нет",
        /// Нарушение выявлено, предписание ещё не выдано.
        NeedPrescription = "нужно предписание",
        /// Предписание выдано, срок исполнения и проверка впереди.
        Active = "предписание действует",
        /// Проверка исполнения: устранено, осталось ответить заявителю.
        Fixed = "устранено",
        /// Проверка исполнения: не устранено, предписание закрыто как «не исполнено», нужно новое.
        NotFixed = "не исполнено",
    }
}

/// Одна причина приоритета: балл обращения — сумма `points` всех причин.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    /// Код причины: `severity`, `season`, `perishable`, `norm`, `reply`, `others`, `prescription`, `repeat`,
    /// `rating`, `manual`.
    pub code: String,
    /// Объяснение для инспектора.
    pub text: String,
    /// Вклад в балл; у ручной поправки (`manual`) бывает отрицательным.
    pub points: i32,
}

/// Управляющая компания коротко: ИНН и название.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UkRef {
    /// ИНН.
    pub inn: String,
    /// Название, как в справочнике: `ООО "Дом Плюс"`.
    pub name: String,
}

/// Тип проблемы коротко: код и название.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProblemRef {
    /// Код типа из `config/problem_types.json`; `topic`, если тип не определён и взята тема обращения.
    pub code: String,
    /// Название для показа.
    pub label: String,
}

/// Счётчики над очередью: по всем специалистам или по одному.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    /// Открытых обращений.
    pub open: i64,
    /// Срок ответа заявителю уже вышел; срочные (тяжесть 2 и 3) не считаются: они в `urgent`.
    pub reply_overdue: i64,
    /// До срока ответа заявителю от 0 до 5 дней; срочные не считаются.
    pub reply_soon: i64,
    /// Тяжесть 2 и 3.
    pub urgent: i64,
    /// Статус УК «ответа нет, срок вышел».
    pub uk_overdue: i64,
    /// Статус УК «ждём ответ». Вторая версия.
    pub uk_waiting: i64,
}

/// Точка на карте.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatLon {
    /// Широта.
    pub lat: f64,
    /// Долгота.
    pub lon: f64,
}

/// Число обращений за месяц. Ряды приходят за два года подряд, включая месяцы без обращений.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonthCount {
    /// Месяц в виде `ГГГГ-ММ`.
    pub month: String,
    /// Сколько обращений.
    pub n: i64,
}

/// Тело ответа с ошибкой (коды 400 и 404): `{"detail": "Обращение не найдено"}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// Текст ошибки для показа.
    pub detail: String,
}

/// Пары «имя — значение» для строки запроса из структуры параметров (`QueueFilters`, `VisitsQuery` и т. п.).
///
/// Пустые поля в пары не попадают. Значения не закодированы: кодирует тот, кто собирает адрес.
pub fn query_pairs<T: Serialize>(query: &T) -> Vec<(String, String)> {
    let Ok(Value::Object(map)) = serde_json::to_value(query) else {
        return Vec::new();
    };
    map.into_iter()
        .filter_map(|(name, value)| match value {
            Value::String(s) => Some((name, s)),
            Value::Bool(b) => Some((name, b.to_string())),
            Value::Number(n) => Some((name, n.to_string())),
            _ => None,
        })
        .collect()
}

/// `skip_serializing_if` для флагов: `false` в запрос не пишется.
pub(crate) fn is_false(flag: &bool) -> bool {
    !*flag
}

/// Поле, которое в одних записях отсутствует, а в других есть и может быть `null`.
///
/// Снаружи `None` — ключа нет, `Some(None)` — ключ есть со значением `null`. Ставится вместе с
/// `default` и `skip_serializing_if = "Option::is_none"`.
pub(crate) mod present_or_null {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(value: &Option<Option<T>>, serializer: S) -> Result<S::Ok, S::Error> {
        value.as_ref().and_then(Option::as_ref).serialize(serializer)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

/// Сумма в рублях: целое число пишется в JSON без дробной части (`25000`, а не `25000.0`), как у прежнего сервера.
pub(crate) fn whole_as_int<S: serde::Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        serializer.serialize_i64(*value as i64)
    } else {
        serializer.serialize_f64(*value)
    }
}
