//! Поиск места по адресу: откуда инспектор выезжает сегодня. Наружу уходит только набранный адрес.
//! Геокодер Яндекса, если в настройках есть `YANDEX_GEOCODER_KEY`, иначе (или если Яндекс не ответил) — OpenStreetMap.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use inspector_dto::Place;
use serde_json::Value;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::params::Query;

const TIMEOUT: Duration = Duration::from_secs(8);
/// Калининградская область: искать только в ней.
const BBOX_YANDEX: &str = "19.6,54.3~22.95,55.35";
const VIEWBOX_OSM: &str = "19.6,55.35,22.95,54.3";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).build().into()
}

fn yandex(key: &str, q: &str) -> Result<Vec<Place>, String> {
    let mut res = agent()
        .get("https://geocode-maps.yandex.ru/v1/")
        .query("apikey", key)
        .query("geocode", q)
        .query("format", "json")
        .query("lang", "ru_RU")
        .query("results", "5")
        .query("bbox", BBOX_YANDEX)
        .query("rspn", "1")
        .call()
        .map_err(|e| e.to_string())?;
    let body: Value = res.body_mut().read_json().map_err(|e| e.to_string())?;
    let members = body["response"]["GeoObjectCollection"]["featureMember"].as_array().cloned().unwrap_or_default();
    Ok(members
        .iter()
        .filter_map(|m| {
            let g = &m["GeoObject"];
            let mut pos = g["Point"]["pos"].as_str()?.split_whitespace().map(str::parse::<f64>);
            let (lon, lat) = (pos.next()?.ok()?, pos.next()?.ok()?);
            let label = g["metaDataProperty"]["GeocoderMetaData"]["text"].as_str()?.trim_start_matches("Россия, ").to_string();
            Some(Place { label, lat, lon })
        })
        .collect())
}

fn osm(q: &str) -> Result<Vec<Place>, String> {
    let mut res = agent()
        .get("https://nominatim.openstreetmap.org/search")
        .header("User-Agent", "inspector-prototype/0.2")
        .query("q", q)
        .query("format", "jsonv2")
        .query("limit", "5")
        .query("countrycodes", "ru")
        .query("viewbox", VIEWBOX_OSM)
        .query("bounded", "1")
        .query("accept-language", "ru")
        .call()
        .map_err(|e| e.to_string())?;
    let body: Value = res.body_mut().read_json().map_err(|e| e.to_string())?;
    Ok(body
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|p| {
            Some(Place {
                label: p["display_name"].as_str()?.to_string(),
                lat: p["lat"].as_str()?.parse().ok()?,
                lon: p["lon"].as_str()?.parse().ok()?,
            })
        })
        .collect())
}

/// `GET /api/geocode?q=`: до пяти мест в Калининградской области по набранному адресу.
pub async fn geocode(State(app): State<AppState>, q: Query) -> ApiResult<Json<Vec<Place>>> {
    let text = q.text("q").unwrap_or("").trim().to_string();
    if text.chars().count() < 3 {
        return Ok(Json(Vec::new()));
    }
    let key = app.settings.get("YANDEX_GEOCODER_KEY").to_string();
    let found = tokio::task::spawn_blocking(move || {
        let from_yandex = if key.is_empty() { Err("нет ключа".to_string()) } else { yandex(&key, &text) };
        match from_yandex {
            Ok(places) if !places.is_empty() => Ok(places),
            _ => osm(&text),
        }
    })
    .await
    .map_err(|_| ApiError::internal("Поиск адреса прервался"))?;
    found
        .map(Json)
        .map_err(|_| ApiError::bad_request("Поиск адреса сейчас недоступен: проверьте интернет на сервере и повторите"))
}
