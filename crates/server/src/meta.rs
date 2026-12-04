//! `GET /api/meta`: «сегодня» прототипа, счётчики и справочники для интерфейса.

use axum::Json;
use axum::extract::State;
use inspector_domain::letters::CITIZEN_KINDS;
use inspector_dto::{EventType, Inspector, MapSettings, MapStart, Meta, ProblemType, Severity};

use crate::app::{AppState, event_title};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::queue::queue_counts;

pub async fn meta(State(app): State<AppState>) -> ApiResult<Json<Meta>> {
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let counts = queue_counts(&db, None).await?;
    let inspectors = db::rows(&db, "select id, name from inspectors order by id", &[])
        .await?
        .iter()
        .map(|r| {
            Ok(Inspector {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
            })
        })
        .collect::<ApiResult<_>>()?;
    let severity = |value: i32| {
        u8::try_from(value)
            .map(Severity)
            .map_err(|_| ApiError::internal("Тяжесть в config/problem_types.json вне диапазона"))
    };
    let (start_lat, start_lon) = app.settings.start();
    Ok(Json(Meta {
        today,
        counts,
        inspectors,
        severity_labels: app
            .types
            .severity_labels()
            .iter()
            .map(|(&value, label)| Ok((severity(value)?, label.clone())))
            .collect::<ApiResult<_>>()?,
        problem_types: app
            .types
            .types()
            .iter()
            .map(|t| {
                Ok(ProblemType {
                    code: t.code.clone(),
                    label: t.label.clone(),
                    severity: severity(t.severity)?,
                    norm_days: t.norm_days,
                    norm_verified: t.norm_verified,
                })
            })
            .collect::<ApiResult<_>>()?,
        event_types: EventType::ALL
            .iter()
            .map(|&kind| (kind, event_title(kind).to_string()))
            .collect(),
        citizen_answer_kinds: CITIZEN_KINDS
            .iter()
            .filter_map(|&(kind, title)| Some((kind.parse().ok()?, title.to_string())))
            .collect(),
        map: MapSettings {
            yandex_key: app.settings.yandex_key(),
            start: MapStart {
                lat: start_lat,
                lon: start_lon,
            },
        },
    }))
}
