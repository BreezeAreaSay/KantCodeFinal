//! Напоминание о завтрашних выездах.
use crate::prelude::*;
use inspector_dto::{VisitsQuery, VisitsResponse};

#[component]
pub fn TomorrowVisits() -> impl IntoView {
    let app = use_app();
    let visits = use_query(
        move || (app.today(), app.inspector.get()),
        |(today, inspector)| async move {
            let day = today.and_then(|d| d.succ_opt());
            if day.is_none() || inspector == 0 { return Ok(None); }
            let query = VisitsQuery { day, inspector: Some(inspector), ..Default::default() };
            api::get_with::<VisitsResponse, _>("/api/visits", &query).await.map(Some)
        },
    );
    view! {
        {move || visits.data.with(|v| v.as_ref().and_then(|v| v.as_ref()).map(|v| {
            let count = v.points.len();
            let addresses = v.points.iter().map(|p| p.address.clone().unwrap_or_else(|| "Адрес не указан".to_string())).collect::<Vec<_>>().join("; ");
            view! { <div class="note"><div><b>{format!("Завтра {} — внести решение в ЕРКНМ", format::count(count as i64, ["выезд", "выезда", "выездов"]))}</b><div>{addresses}</div></div></div> }
        }))}
    }
}
