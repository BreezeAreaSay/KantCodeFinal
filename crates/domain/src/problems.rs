//! Тип проблемы по тексту обращения: правила из config/problem_types.json.
//!
//! Работает без нейросети. Модель, если подключена, может заменить результат,
//! но приоритет считается и без неё.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{Datelike, Days, NaiveDate};
use regex::{Regex, RegexSet};
use serde::{Deserialize, Serialize};

use crate::pycompat::{collapse_ws, lower_e, shadow, translate};

/// Что спросить у управляющей компании по этому типу проблемы.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub about: String,
    pub questions: Vec<String>,
    pub attachments: String,
}

/// Тип проблемы, как он записан в конфиге (раздел `types` и `fallback`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemType {
    pub code: String,
    #[serde(default)]
    pub label: String,
    pub severity: i32,
    #[serde(default)]
    pub severity_in_season: Option<i32>,
    /// [месяц начала, месяц конца]
    #[serde(default)]
    pub season: Option<[u32; 2]>,
    #[serde(default)]
    pub perishable: bool,
    /// Предельный срок устранения в сутках, 0 — немедленно.
    #[serde(default)]
    pub norm_days: Option<i32>,
    #[serde(default)]
    pub norm_verified: bool,
    #[serde(default)]
    pub norm_text: Option<String>,
    /// Ключ в `norm_sources`.
    #[serde(default)]
    pub norm_source: Option<String>,
    #[serde(default)]
    pub apartment: bool,
    /// Код категории из раздела `categories`; у запасного типа не задан.
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub patterns: Vec<String>,
    #[serde(default)]
    pub request: Option<Request>,
}

/// Категория обращений (раздел `categories`): так инспектор сортирует очередь по теме.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub code: String,
    pub label: String,
    /// Шаблоны для обращений без своего типа: ищутся по теме обращения.
    #[serde(default)]
    pub topics: Vec<String>,
}

/// Веса причин приоритета (раздел `weights`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weights {
    /// Тяжесть -> балл. В JSON ключи — строки «0»…«3».
    pub severity: BTreeMap<i32, i32>,
    pub in_season: i32,
    pub norm_overdue_base: i32,
    pub norm_overdue_per_day: i32,
    pub norm_overdue_max: i32,
    pub perishable: i32,
    pub reply_overdue: i32,
    pub reply_3_days: i32,
    pub reply_7_days: i32,
    pub reply_14_days: i32,
    /// Срок проверки вышел, а контрольное мероприятие не назначено.
    pub inspect_overdue: i32,
    /// До срока проверки не больше трёх дней.
    pub inspect_3_days: i32,
    /// До срока проверки от четырёх до семи дней.
    pub inspect_7_days: i32,
    pub other_applicant: i32,
    pub other_applicants_max: i32,
    pub prescription_same: i32,
    pub prescription_other: i32,
    pub repeat_applicant: i32,
    pub low_rating: i32,
    pub low_rating_threshold: i32,
}

/// Содержимое config/problem_types.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub version: i32,
    #[serde(default)]
    pub note: String,
    pub norm_sources: BTreeMap<String, String>,
    /// Тяжесть -> подпись. В JSON ключи — строки «0»…«3».
    pub severity_labels: BTreeMap<i32, String>,
    pub weights: Weights,
    /// Срок ответа заявителю, дней.
    pub reply_days: i32,
    /// Срок проверки: через сколько дней от поступления нужно организовать контрольное мероприятие.
    /// Тяжесть -> дни. В JSON ключи — строки «0»…«3».
    pub inspect_days: BTreeMap<i32, i32>,
    /// Срок проверки не позже срока ответа заявителю минус столько дней.
    pub inspect_before_reply_days: i32,
    /// Срок ответа управляющей компании, рабочих дней.
    pub uk_answer_days: i32,
    /// Категории обращений в порядке показа; он же порядок проверки тем.
    #[serde(default)]
    pub categories: Vec<Category>,
    /// Порядок важен: срабатывает первый подходящий тип.
    pub types: Vec<ProblemType>,
    pub fallback: ProblemType,
}

/// По чему определён тип. В JSON — «текст», «сохранено» или «тема».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MatchedBy {
    /// Шаблон сработал на тексте обращения.
    #[serde(rename = "текст")]
    Text,
    /// Код типа уже записан у обращения.
    #[serde(rename = "сохранено")]
    Saved,
    /// Ни один тип не подошёл: название берётся из темы обращения.
    #[serde(rename = "тема")]
    Topic,
}

/// Описание типа проблемы для одного обращения: то, что возвращают `classify` и `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    pub label: String,
    pub severity: i32,
    pub severity_in_season: Option<i32>,
    pub season: Option<[u32; 2]>,
    pub perishable: bool,
    pub norm_days: Option<i32>,
    pub norm_verified: bool,
    pub norm_text: String,
    /// Название документа-источника норматива, пусто — источника нет.
    pub norm_source: String,
    /// Нужен ли номер квартиры в письме.
    pub apartment: bool,
    pub matched_by: MatchedBy,
    /// Кусок текста, на котором сработал шаблон.
    pub matched_fragment: String,
    pub request: Request,
}

impl Problem {
    /// Тяжесть на день `date`: в сезон опасной проблемы она может быть выше обычной.
    pub fn severity_on(&self, date: NaiveDate) -> i32 {
        match self.severity_in_season {
            Some(seasonal) if in_season(self.season, date.month()) => self.severity.max(seasonal),
            _ => self.severity,
        }
    }
}

/// Почему конфиг не загрузился.
#[derive(Debug)]
pub enum ConfigError {
    /// Файл не найден ни по `PROBLEM_TYPES`, ни в `config/`.
    NotFound,
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Json(serde_json::Error),
    /// Шаблон типа не компилируется.
    Pattern {
        code: String,
        source: Box<regex::Error>,
    },
    /// Конфиг разобран, но в нём не хватает нужного.
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NotFound => {
                write!(
                    f,
                    "config/problem_types.json не найден: задайте путь в переменной PROBLEM_TYPES"
                )
            }
            ConfigError::Io { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            ConfigError::Json(e) => write!(f, "конфиг типов проблем не разобран: {e}"),
            ConfigError::Pattern { code, source } => {
                write!(f, "шаблон типа «{code}» не компилируется: {source}")
            }
            ConfigError::Invalid(what) => write!(f, "конфиг типов проблем: {what}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Io { source, .. } => Some(source),
            ConfigError::Json(e) => Some(e),
            ConfigError::Pattern { source, .. } => Some(source.as_ref()),
            ConfigError::NotFound | ConfigError::Invalid(_) => None,
        }
    }
}

/// Правила определения типа проблемы. Шаблоны компилируются один раз при загрузке.
#[derive(Debug, Clone)]
pub struct ProblemTypes {
    cfg: Config,
    by_code: HashMap<String, usize>,
    fallback_request: Request,
    /// Все типы одним проходом по тексту: какой из них сработал первым.
    any: RegexSet,
    /// Шаблон каждого типа: нужен, чтобы достать сработавший кусок текста.
    rx: Vec<Regex>,
    /// В шаблонах есть `\b`: искать надо по «тени» текста, где граница слова такая же, как в Python.
    boundary: bool,
    /// Шаблоны тем каждой категории, в порядке `categories`.
    topic_rx: Vec<Option<Regex>>,
}

impl ProblemTypes {
    /// Конфиг из файла.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_str(&json)
    }

    /// Конфиг из строки с JSON.
    #[allow(clippy::should_implement_trait)] // FromStr тоже есть, а этот метод зовётся без импорта трейта
    pub fn from_str(json: &str) -> Result<Self, ConfigError> {
        Self::new(serde_json::from_str(json).map_err(ConfigError::Json)?)
    }

    /// Конфиг из места по умолчанию, см. [`ProblemTypes::default_path`].
    pub fn load_default() -> Result<Self, ConfigError> {
        Self::from_path(Self::default_path().ok_or(ConfigError::NotFound)?)
    }

    /// Где лежит конфиг: переменная окружения `PROBLEM_TYPES`, иначе `config/problem_types.json`
    /// от текущей папки, иначе от корня рабочего пространства (вверх от папки пакета при сборке).
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("PROBLEM_TYPES").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(path));
        }
        let rel = Path::new("config").join("problem_types.json");
        if rel.is_file() {
            return Some(rel);
        }
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|dir| dir.join(&rel))
            .find(|p| p.is_file())
    }

    /// Проверяет конфиг и компилирует шаблоны.
    pub fn new(cfg: Config) -> Result<Self, ConfigError> {
        let invalid = |what: String| Err(ConfigError::Invalid(what));
        let Some(fallback_request) = cfg.fallback.request.clone() else {
            return invalid("у fallback нет раздела request".into());
        };
        // тяжесть без подписи или веса сломала бы расчёт приоритета — лучше узнать об этом при запуске
        for t in cfg.types.iter().chain([&cfg.fallback]) {
            for severity in [Some(t.severity), t.severity_in_season]
                .into_iter()
                .flatten()
            {
                if !cfg.severity_labels.contains_key(&severity)
                    || !cfg.weights.severity.contains_key(&severity)
                {
                    return invalid(format!(
                        "у типа «{}» тяжесть {severity}, для неё нет подписи или веса",
                        t.code
                    ));
                }
            }
        }
        // срок проверки есть у каждой тяжести, и он не уходит за срок ответа заявителю
        for severity in cfg.severity_labels.keys() {
            match cfg.inspect_days.get(severity) {
                None => {
                    return invalid(format!(
                        "для тяжести {severity} нет срока проверки в inspect_days"
                    ));
                }
                Some(&days) if days < 0 => {
                    return invalid(format!(
                        "срок проверки для тяжести {severity} отрицательный: {days}"
                    ));
                }
                Some(_) => {}
            }
        }
        if cfg.inspect_before_reply_days < 0 || cfg.inspect_before_reply_days > cfg.reply_days {
            return invalid(format!(
                "inspect_before_reply_days = {} не помещается в срок ответа {} дн.",
                cfg.inspect_before_reply_days, cfg.reply_days
            ));
        }
        let mut sources = Vec::with_capacity(cfg.types.len());
        let mut rx = Vec::with_capacity(cfg.types.len());
        let mut boundary = false;
        for t in &cfg.types {
            if t.patterns.is_empty() {
                return invalid(format!("у типа «{}» нет шаблонов", t.code));
            }
            let joined = t
                .patterns
                .iter()
                .map(|p| format!("(?:{p})"))
                .collect::<Vec<_>>()
                .join("|");
            let translated = translate(&joined);
            let compiled = Regex::new(&translated.source).map_err(|e| ConfigError::Pattern {
                code: t.code.clone(),
                source: Box::new(e),
            })?;
            rx.push(compiled);
            boundary |= translated.boundary;
            sources.push(translated.source);
        }
        let mut seen = std::collections::HashSet::new();
        for c in &cfg.categories {
            if !seen.insert(c.code.as_str()) {
                return invalid(format!("категория «{}» записана дважды", c.code));
            }
        }
        for t in &cfg.types {
            if let Some(code) = t.category.as_deref()
                && !seen.contains(code)
            {
                return invalid(format!(
                    "у типа «{}» категория «{code}», которой нет в разделе categories",
                    t.code
                ));
            }
        }
        let mut topic_rx = Vec::with_capacity(cfg.categories.len());
        for c in &cfg.categories {
            if c.topics.is_empty() {
                topic_rx.push(None);
                continue;
            }
            let joined = c
                .topics
                .iter()
                .map(|p| format!("(?:{p})"))
                .collect::<Vec<_>>()
                .join("|");
            topic_rx.push(Some(Regex::new(&joined).map_err(|e| ConfigError::Pattern {
                code: format!("категория {}", c.code),
                source: Box::new(e),
            })?));
        }
        let any = RegexSet::new(&sources).map_err(|e| ConfigError::Pattern {
            code: "все типы вместе".into(),
            source: Box::new(e),
        })?;
        let by_code = cfg
            .types
            .iter()
            .enumerate()
            .map(|(i, t)| (t.code.clone(), i))
            .collect();
        Ok(ProblemTypes {
            cfg,
            by_code,
            fallback_request,
            any,
            rx,
            boundary,
            topic_rx,
        })
    }

    /// Весь конфиг: `reply_days`, `uk_answer_days`, `weights` и остальное.
    pub fn cfg(&self) -> &Config {
        &self.cfg
    }

    /// Категории в порядке показа.
    pub fn categories(&self) -> &[Category] {
        &self.cfg.categories
    }

    /// Категория по коду.
    pub fn category(&self, code: &str) -> Option<&Category> {
        self.cfg.categories.iter().find(|c| c.code == code)
    }

    /// Категория обращения: у обращения с известным типом — категория типа, иначе первая категория,
    /// чей шаблон нашёл что-то в теме. Не нашлась — `None`: такое обращение видно только без выбора категории.
    pub fn category_of(&self, code: Option<&str>, subsubject: Option<&str>) -> Option<&Category> {
        if let Some(typ) = code.and_then(|code| self.by_code(code)) {
            return typ.category.as_deref().and_then(|c| self.category(c));
        }
        let topic = Self::norm(subsubject.unwrap_or_default());
        if topic.is_empty() {
            return None;
        }
        self.cfg
            .categories
            .iter()
            .zip(&self.topic_rx)
            .find(|(_, rx)| rx.as_ref().is_some_and(|rx| rx.is_match(&topic)))
            .map(|(c, _)| c)
    }

    /// Типы в порядке конфига.
    pub fn types(&self) -> &[ProblemType] {
        &self.cfg.types
    }

    /// Тип по коду. Запасного типа («topic») здесь нет, как и в Python.
    pub fn by_code(&self, code: &str) -> Option<&ProblemType> {
        self.by_code.get(code).map(|&i| &self.cfg.types[i])
    }

    pub fn weights(&self) -> &Weights {
        &self.cfg.weights
    }

    /// Тяжесть -> подпись.
    pub fn severity_labels(&self) -> &BTreeMap<i32, String> {
        &self.cfg.severity_labels
    }

    /// Срок ответа заявителю: `reply_days` дней от поступления.
    pub fn reply_due(&self, received: NaiveDate) -> NaiveDate {
        plus_days(received, i64::from(self.cfg.reply_days))
    }

    /// Срок инспектора: дата, к которой нужно организовать контрольное мероприятие. Считается от поступления
    /// по тяжести обращения в день поступления (раздел `inspect_days` конфига) и не бывает позже срока ответа
    /// заявителю минус `inspect_before_reply_days`. Тяжесть берётся на день поступления, а не на сегодня:
    /// иначе срок сдвигался бы сам, когда у проблемы начинается сезон.
    pub fn inspect_due(&self, problem: &Problem, received: NaiveDate) -> NaiveDate {
        let severity = problem.severity_on(received);
        let latest = i64::from(self.cfg.reply_days) - i64::from(self.cfg.inspect_before_reply_days);
        let days = self
            .cfg
            .inspect_days
            .get(&severity)
            .map_or(latest, |&d| i64::from(d).min(latest));
        plus_days(received, days)
    }

    /// Подпись тяжести; пусто, если такой тяжести в конфиге нет.
    pub fn severity_label(&self, severity: i32) -> &str {
        self.cfg
            .severity_labels
            .get(&severity)
            .map_or("", String::as_str)
    }

    fn norm(text: &str) -> String {
        collapse_ws(&lower_e(text))
    }

    /// Возвращает описание типа: код, название, тяжесть, норматив и то, по чему тип определён.
    pub fn classify(&self, text: &str, subsubject: &str) -> Problem {
        let t = Self::norm(text);
        let hay = if self.boundary {
            shadow(&t)
        } else {
            Cow::Borrowed(t.as_str())
        };
        if let Some(i) = self.any.matches(&hay).iter().next()
            && let Some(m) = self.rx[i].find(&hay)
        {
            return self.describe_type(&self.cfg.types[i], MatchedBy::Text, &t[m.range()]);
        }
        self.describe_fallback(subsubject)
    }

    /// Описание типа по сохранённому коду. Неизвестный или пустой код — запасной тип с названием из темы.
    pub fn describe(&self, code: &str, subsubject: &str) -> Problem {
        match self.by_code(code) {
            Some(typ) => self.describe_type(typ, MatchedBy::Saved, ""),
            None => self.describe_fallback(subsubject),
        }
    }

    fn describe_fallback(&self, subsubject: &str) -> Problem {
        let mut problem = self.describe_type(&self.cfg.fallback, MatchedBy::Topic, "");
        problem.label = if subsubject.is_empty() {
            "Иное"
        } else {
            subsubject
        }
        .to_string();
        problem
    }

    fn describe_type(&self, typ: &ProblemType, matched_by: MatchedBy, fragment: &str) -> Problem {
        let norm_source = typ
            .norm_source
            .as_ref()
            .and_then(|key| self.cfg.norm_sources.get(key));
        Problem {
            code: typ.code.clone(),
            label: typ.label.clone(),
            severity: typ.severity,
            severity_in_season: typ.severity_in_season,
            season: typ.season,
            perishable: typ.perishable,
            norm_days: typ.norm_days,
            norm_verified: typ.norm_verified,
            norm_text: typ.norm_text.clone().unwrap_or_default(),
            norm_source: norm_source.cloned().unwrap_or_default(),
            apartment: typ.apartment,
            matched_by,
            matched_fragment: fragment.to_string(),
            request: typ
                .request
                .clone()
                .unwrap_or_else(|| self.fallback_request.clone()),
        }
    }
}

impl FromStr for ProblemTypes {
    type Err = ConfigError;

    fn from_str(json: &str) -> Result<Self, ConfigError> {
        ProblemTypes::from_str(json)
    }
}

/// Дата через `days` дней; за пределами календаря — сама дата.
fn plus_days(date: NaiveDate, days: i64) -> NaiveDate {
    u64::try_from(days)
        .ok()
        .and_then(|n| date.checked_add_days(Days::new(n)))
        .unwrap_or(date)
}

/// season = [месяц начала, месяц конца], может переходить через Новый год.
pub fn in_season(season: Option<[u32; 2]>, month: u32) -> bool {
    let Some([a, b]) = season else {
        return false;
    };
    if a <= b {
        a <= month && month <= b
    } else {
        month >= a || month <= b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Шаблон с `\b` в конфиге: граница слова как в Python. Ответы посчитаны в Python на том же конфиге.
    #[test]
    fn word_boundary_in_config_patterns() {
        let path = ProblemTypes::default_path().expect("конфиг найден");
        let mut cfg: Config =
            serde_json::from_str(&std::fs::read_to_string(path).expect("конфиг читается"))
                .expect("конфиг разобран");
        cfg.types[0].patterns = vec![r"\bкв\b".into(), r"газ\B".into()];
        let types = ProblemTypes::new(cfg).expect("конфиг годится");
        assert!(types.boundary);
        let cases = [
            ("кв²", "topic", ""),
            ("кв\u{301} 5", "gas", "кв"),
            ("Кв\u{200d}", "gas", "кв"),
            ("под кв", "gas", "кв"),
            ("квартал", "topic", ""),
            ("газ", "topic", ""),
            ("газ½", "gas", "газ"),
            ("газ\u{301}", "topic", ""),
            ("газы", "gas", "газ"),
        ];
        for (text, code, fragment) in cases {
            let p = types.classify(text, "");
            assert_eq!(
                (p.code.as_str(), p.matched_fragment.as_str()),
                (code, fragment),
                "{text:?}"
            );
        }
    }

    #[test]
    fn season_wraps_over_new_year() {
        assert!(
            in_season(Some([10, 4]), 12)
                && in_season(Some([10, 4]), 4)
                && !in_season(Some([10, 4]), 7)
        );
        assert!(in_season(Some([6, 8]), 6) && !in_season(Some([6, 8]), 9));
        assert!(!in_season(None, 1));
    }
}
