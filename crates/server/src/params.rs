//! Разбор параметров запроса и тела. Правила те же, что у прежнего сервера (FastAPI): какие строки считаются
//! числом, флагом и датой, какие поля обязательны. Ошибка — код 422 и одна понятная строка.

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use chrono::NaiveDate;
use serde_json::{Map, Value};

use crate::error::{ApiError, ApiResult};

/// Целое из строки: пробелы по краям, знак, `1_000`, `12.0` — как принимает pydantic. Слишком большое число
/// прижимается к границе `i64`: такого номера всё равно нет.
fn int_from_str(s: &str) -> Option<i64> {
    let s = s.trim();
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits = match digits.split_once('.') {
        Some((whole, zeros)) if zeros.bytes().all(|b| b == b'0') => whole,
        Some(_) => return None,
        None => digits,
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut value: i64 = 0;
    for b in digits.bytes().filter(|&b| b != b'_') {
        if !b.is_ascii_digit() {
            return None;
        }
        let digit = i64::from(b - b'0');
        value = value
            .saturating_mul(10)
            .saturating_add(if negative { -digit } else { digit });
    }
    Some(value)
}

fn date_from_str(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    // дата со временем годится, только если время — ровно полночь
    let day = match s.split_once(['T', ' ']) {
        Some((day, time))
            if time
                .trim_end_matches('Z')
                .bytes()
                .all(|b| b"0:.".contains(&b)) =>
        {
            day
        }
        Some(_) => return None,
        None => s,
    };
    let valid_shape = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !valid_shape {
        return None;
    }
    day.parse().ok().filter(|d: &NaiveDate| *d >= first_day())
}

/// 0001-01-01: раньше дат в Python нет.
fn first_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or(NaiveDate::MIN)
}

/// Номер специалиста: целое, которое помещается в столбец базы; иначе — заведомо несуществующий номер.
pub fn inspector_id(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX })
}

/// Число из пути запроса: `/api/appeals/{id}`.
pub fn path_int(raw: &str, what: &str) -> ApiResult<i64> {
    int_from_str(raw).ok_or_else(|| {
        ApiError::unprocessable(format!("{what} в адресе запроса должен быть целым числом"))
    })
}

/// Параметры строки запроса. Если параметр повторён, действует последнее значение.
#[derive(Debug, Default)]
pub struct Query(Vec<(String, String)>);

impl<S: Send + Sync> FromRequestParts<S> for Query {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        axum::extract::Query::<Vec<(String, String)>>::try_from_uri(&parts.uri)
            .map(|q| Query(q.0))
            .map_err(|_| ApiError::unprocessable("Строка запроса не разобрана"))
    }
}

impl Query {
    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Query(
            pairs
                .iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn required_text(&self, name: &str) -> ApiResult<&str> {
        self.text(name)
            .ok_or_else(|| ApiError::unprocessable(format!("Не хватает параметра {name}")))
    }

    pub fn int(&self, name: &str) -> ApiResult<Option<i64>> {
        self.text(name)
            .map(|raw| {
                int_from_str(raw).ok_or_else(|| {
                    ApiError::unprocessable(format!("Параметр {name}: нужно целое число"))
                })
            })
            .transpose()
    }

    pub fn required_int(&self, name: &str) -> ApiResult<i64> {
        self.required_text(name)?;
        Ok(self.int(name)?.unwrap_or_default())
    }

    /// Целое с границами; `None` — границы нет.
    pub fn int_within(
        &self,
        name: &str,
        default: i64,
        min: Option<i64>,
        max: Option<i64>,
    ) -> ApiResult<i64> {
        let value = self.int(name)?.unwrap_or(default);
        if let Some(min) = min.filter(|&min| value < min) {
            return Err(ApiError::unprocessable(format!(
                "Параметр {name}: не меньше {min}"
            )));
        }
        if let Some(max) = max.filter(|&max| value > max) {
            return Err(ApiError::unprocessable(format!(
                "Параметр {name}: не больше {max}"
            )));
        }
        Ok(value)
    }

    /// Флаг: без параметра — `false`.
    pub fn flag(&self, name: &str) -> ApiResult<bool> {
        let Some(raw) = self.text(name) else {
            return Ok(false);
        };
        match raw.trim().to_lowercase().as_str() {
            "1" | "true" | "t" | "yes" | "y" | "on" => Ok(true),
            "0" | "false" | "f" | "no" | "n" | "off" => Ok(false),
            _ => Err(ApiError::unprocessable(format!(
                "Параметр {name}: нужно true или false"
            ))),
        }
    }

    pub fn float(&self, name: &str) -> ApiResult<Option<f64>> {
        self.text(name)
            .map(|raw| {
                raw.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| ApiError::unprocessable(format!("Параметр {name}: нужно число")))
            })
            .transpose()
    }

    pub fn date(&self, name: &str) -> ApiResult<Option<NaiveDate>> {
        self.text(name)
            .map(|raw| {
                date_from_str(raw).ok_or_else(|| {
                    ApiError::unprocessable(format!("Параметр {name}: нужна дата ГГГГ-ММ-ДД"))
                })
            })
            .transpose()
    }
}

/// Тело запроса — объект JSON. Поля достаются по одному, с понятной ошибкой на каждое.
#[derive(Debug)]
pub struct Body(Map<String, Value>);

impl<S: Send + Sync> FromRequest<S> for Body {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        // без заголовка тело читается как JSON, с чужим типом — нет: так делает и прежний сервер
        let json = match req.headers().get(CONTENT_TYPE) {
            None => true,
            Some(value) => value.to_str().is_ok_and(|ct| {
                let mime = ct
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                mime == "application/json"
                    || (mime.starts_with("application/") && mime.ends_with("+json"))
            }),
        };
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|_| ApiError::too_large("Тело запроса слишком большое"))?;
        if !json {
            return Err(ApiError::unprocessable(
                "Тело запроса должно быть в формате JSON (Content-Type: application/json)",
            ));
        }
        Body::parse(&bytes)
    }
}

impl Body {
    pub fn parse(bytes: &[u8]) -> ApiResult<Self> {
        if bytes.is_empty() {
            return Err(ApiError::unprocessable(
                "Тело запроса пустое: нужен объект JSON",
            ));
        }
        match serde_json::from_slice(bytes) {
            Ok(Value::Object(map)) => Ok(Body(map)),
            Ok(_) => Err(ApiError::unprocessable(
                "Тело запроса должно быть объектом JSON",
            )),
            Err(e) => Err(ApiError::unprocessable(format!(
                "Тело запроса — не JSON: строка {}, позиция {}",
                e.line(),
                e.column()
            ))),
        }
    }

    pub fn of(value: &Value, what: &str) -> ApiResult<Self> {
        match value {
            Value::Object(map) => Ok(Body(map.clone())),
            _ => Err(ApiError::unprocessable(format!("{what}: нужен объект"))),
        }
    }

    /// Значение поля; `None` — поля нет.
    fn field(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    fn missing(name: &str) -> ApiError {
        ApiError::unprocessable(format!("Не хватает поля {name}"))
    }

    fn as_text(name: &str, value: &Value) -> ApiResult<String> {
        value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| ApiError::unprocessable(format!("Поле {name}: нужна строка")))
    }

    fn as_int(name: &str, value: &Value) -> ApiResult<i64> {
        let int = match value {
            Value::Number(n) => n
                .as_i64()
                .or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
            Value::String(s) => int_from_str(s),
            _ => None,
        };
        int.ok_or_else(|| ApiError::unprocessable(format!("Поле {name}: нужно целое число")))
    }

    /// Обязательная строка.
    pub fn text(&self, name: &str) -> ApiResult<String> {
        Self::as_text(name, self.field(name).ok_or_else(|| Self::missing(name))?)
    }

    /// Необязательная строка: поля нет или в нём `null` — `None`.
    pub fn text_opt(&self, name: &str) -> ApiResult<Option<String>> {
        match self.field(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Self::as_text(name, value).map(Some),
        }
    }

    /// Строка со значением по умолчанию: поля может не быть, но `null` в нём — ошибка.
    pub fn text_or_default(&self, name: &str) -> ApiResult<Option<String>> {
        self.field(name)
            .map(|value| Self::as_text(name, value))
            .transpose()
    }

    pub fn int(&self, name: &str) -> ApiResult<i64> {
        Self::as_int(name, self.field(name).ok_or_else(|| Self::missing(name))?)
    }

    pub fn int_opt(&self, name: &str) -> ApiResult<Option<i64>> {
        match self.field(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Self::as_int(name, value).map(Some),
        }
    }

    pub fn int_or_default(&self, name: &str) -> ApiResult<Option<i64>> {
        self.field(name)
            .map(|value| Self::as_int(name, value))
            .transpose()
    }

    pub fn date(&self, name: &str) -> ApiResult<NaiveDate> {
        self.field(name)
            .ok_or_else(|| Self::missing(name))?
            .as_str()
            .and_then(date_from_str)
            .ok_or_else(|| ApiError::unprocessable(format!("Поле {name}: нужна дата ГГГГ-ММ-ДД")))
    }

    /// Объект; поля нет — пустой объект.
    pub fn object_or_empty(&self, name: &str) -> ApiResult<Value> {
        match self.field(name) {
            None => Ok(Value::Object(Map::new())),
            Some(value @ Value::Object(_)) => Ok(value.clone()),
            Some(_) => Err(ApiError::unprocessable(format!(
                "Поле {name}: нужен объект"
            ))),
        }
    }

    pub fn list(&self, name: &str) -> ApiResult<&Vec<Value>> {
        self.field(name)
            .ok_or_else(|| Self::missing(name))?
            .as_array()
            .ok_or_else(|| ApiError::unprocessable(format!("Поле {name}: нужен список")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints_like_pydantic() {
        for (raw, want) in [
            ("12", Some(12)),
            (" 12 ", Some(12)),
            ("+7", Some(7)),
            ("-5", Some(-5)),
            ("007", Some(7)),
            ("12.0", Some(12)),
            ("12.", Some(12)),
            ("1_000", Some(1000)),
            ("12.5", None),
            ("1e3", None),
            ("", None),
            ("abc", None),
            ("_1", None),
            ("1__0", None),
            ("--1", None),
            ("99999999999999999999999", Some(i64::MAX)),
            ("-99999999999999999999999", Some(i64::MIN)),
        ] {
            assert_eq!(int_from_str(raw), want, "{raw:?}");
        }
        assert_eq!(inspector_id(7), 7);
        assert_eq!(inspector_id(i64::MAX), i32::MAX);
    }

    #[test]
    fn query_values() {
        let q = Query::from_pairs(&[
            ("limit", "10"),
            ("limit", "300"),
            ("urgent", "TRUE"),
            ("soon", "нет"),
            ("day", "2026-11-17"),
            ("bad_day", "17.11.2026"),
            ("lat", "54.7"),
            ("lon", "nan"),
        ]);
        assert_eq!(q.int("limit").ok(), Some(Some(300)));
        assert_eq!(q.int("offset").ok(), Some(None));
        assert_eq!(
            q.int_within("limit", 50, None, Some(200))
                .err()
                .map(|e| e.status.as_u16()),
            Some(422)
        );
        assert_eq!(q.int_within("offset", 0, None, Some(200)).ok(), Some(0));
        assert_eq!(q.flag("urgent").ok(), Some(true));
        assert_eq!(q.flag("uk_waiting").ok(), Some(false));
        assert!(q.flag("soon").is_err());
        assert_eq!(
            q.date("day").ok().flatten(),
            NaiveDate::from_ymd_opt(2026, 11, 17)
        );
        assert!(q.date("bad_day").is_err());
        assert_eq!(q.float("lat").ok(), Some(Some(54.7)));
        assert!(q.float("lon").is_err());
        assert!(q.required_int("assignee").is_err());
    }

    #[test]
    fn dates() {
        assert_eq!(
            date_from_str("2026-11-17T00:00:00"),
            NaiveDate::from_ymd_opt(2026, 11, 17)
        );
        assert_eq!(date_from_str("2026-11-17T10:00:00"), None);
        assert_eq!(date_from_str("2026-2-3"), None);
        assert_eq!(date_from_str("2026-02-30"), None);
        assert_eq!(date_from_str("0000-01-01"), None);
    }

    #[test]
    fn body_fields() {
        let body = Body::parse(
            r#"{"text": "т", "n": "5", "f": 7.0, "x": null, "p": {"a": 1}, "bad": 1.5}"#.as_bytes(),
        )
        .expect("объект");
        assert_eq!(body.text("text").ok().as_deref(), Some("т"));
        assert_eq!(
            body.text("нет").err().map(|e| e.detail),
            Some("Не хватает поля нет".to_string())
        );
        assert_eq!(body.int("n").ok(), Some(5));
        assert_eq!(body.int("f").ok(), Some(7));
        assert!(body.int("bad").is_err());
        assert_eq!(body.int_opt("x").ok(), Some(None));
        assert!(body.int_or_default("x").is_err());
        assert_eq!(body.text_opt("x").ok(), Some(None));
        assert!(body.text_opt("n").is_ok() && body.text_opt("f").is_err());
        assert_eq!(
            body.object_or_empty("p").ok(),
            Some(serde_json::json!({"a": 1}))
        );
        assert_eq!(body.object_or_empty("q").ok(), Some(serde_json::json!({})));
        assert!(body.object_or_empty("x").is_err());
        assert!(
            Body::parse(b"[1]").is_err() && Body::parse(b"{").is_err() && Body::parse(b"").is_err()
        );
    }
}
