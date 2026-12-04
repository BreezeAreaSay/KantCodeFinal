//! Выезды: куда специалист едет в выбранный день, в каком порядке и как это выглядит на карте.
//! Порядок объезда и длину маршрута считает сервер; здесь — список, карта и ссылка на маршрут в Яндекс Картах.
mod map;

use chrono::{Datelike, NaiveDate};
use dto::{InspectorId, VisitPoint, VisitsQuery, VisitsResponse};
use inspector_web_ui::prelude::*;
use map::{RouteMap, Scene, Stop};

/// Ответ сервера и то, для кого его спрашивали. Общий маршрут есть только у выездов одного специалиста.
#[derive(Clone, Debug, PartialEq)]
struct Loaded {
    mine: bool,
    resp: VisitsResponse,
}

fn address(point: &VisitPoint) -> String {
    point.address.clone().unwrap_or_else(|| "Адрес не указан".to_string())
}

fn located(point: &VisitPoint) -> bool {
    point.lat.is_some() && point.lon.is_some()
}

/// «около 19 км по прямой»: сервер считает круг от старта через все адреса и обратно, без учёта дорог.
fn length_text(km: f64) -> String {
    let rounded = km.round() as i64;
    if rounded < 1 { "меньше километра по прямой".to_string() } else { format!("около {}\u{a0}км по прямой", format::number(rounded)) }
}

/// Строка-итог под заголовком: «6 выездов на сегодня, 17 ноября · около 19 км по прямой».
fn summary(v: &Loaded, today: Option<NaiveDate>) -> String {
    let day = v.resp.day;
    let is_today = today == Some(day);
    // день другого года пишем с годом: «05.01.2027»
    let date = if today.is_some_and(|t| t.year() != day.year()) { format::date_full(day) } else { format::date_words(day) };
    let count = v.resp.points.len() as i64;
    if count == 0 {
        return if is_today { format!("На сегодня, {date}, выездов нет") } else { format!("На {date} выездов нет") };
    }
    let mut text = format::count(count, format::VISITS);
    if !v.mine {
        text.push_str(" отдела");
    }
    text.push_str(&if is_today { format!(" на сегодня, {date}") } else { format!(" на {date}") });
    // длина круга имеет смысл только для одного специалиста
    if let Some(km) = v.resp.km_straight.filter(|_| v.mine) {
        text.push_str(&format!(" · {}", length_text(km)));
    }
    text
}

/// Что показать на карте. Номера меток — те же, что в списке; дома без координат на карту не попадают.
fn scene_of(v: &Loaded, inspector_name: impl Fn(InspectorId) -> String) -> Scene {
    let stops: Vec<Stop> = v
        .resp
        .points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let n = i + 1;
            let mut label = format!("{n}. {}", address(p));
            if let Some(id) = p.inspector.filter(|_| !v.mine) {
                label.push_str(&format!(" · {}", inspector_name(id)));
            }
            Some(Stop { lat: p.lat?, lon: p.lon?, n, label })
        })
        .collect();
    // Маршрут есть, только если это выезды одного специалиста и порядок посчитал сервер: иначе это был бы объезд по алфавиту.
    let route = v.mine && v.resp.ordered && !stops.is_empty();
    Scene { start: v.resp.start.filter(|_| route), stops, line: route }
}

/// Ссылка на маршрут в Яндекс Картах: старт, точки по порядку, снова старт.
/// В `rtext` координаты идут в порядке «широта,долгота», точки разделяет «~»; `rtt=auto` — на автомобиле.
fn route_url(scene: &Scene) -> Option<String> {
    let start = scene.start.filter(|_| scene.line)?;
    let start = format!("{},{}", start.lat, start.lon);
    let mut points = vec![start.clone()];
    points.extend(scene.stops.iter().map(|s| format!("{},{}", s.lat, s.lon)));
    points.push(start);
    Some(format!("https://yandex.ru/maps/?rtext={}&rtt=auto", points.join("~")))
}

/// Строка списка: номер, адрес-ссылка на дом и справа номер предписания или ссылка на обращение;
/// ниже — вид выезда и суть. `inspector` — чей это выезд: открывает нижнюю строку, когда показаны выезды всего отдела.
#[component]
fn VisitRow(n: usize, point: VisitPoint, #[prop(optional_no_strip)] inspector: Option<String>) -> impl IntoView {
    let on_map = located(&point);
    let address = address(&point);
    view! {
        <li class="visit">
            <span class=if on_map { "num-badge" } else { "num-badge num-badge--off" }>{n}</span>
            <div class="visit__title">
                <A href=routes::house(point.house_id) attr:class="visit__addr">{address}</A>
                {(!on_map).then(|| view! {
                    <span class="chip chip--outline" title="Координаты дома не найдены, на карте его нет">"нет координат"</span>
                })}
            </div>
            <div class="visit__ref">
                {point.prescription_id.map(|id| view! { <span title="Номер предписания">{id}</span><DemoTag/> })}
                {point.appeal_id.map(|id| view! { <A href=routes::appeal(id)>{format!("обращение №\u{a0}{id}")}</A> })}
            </div>
            <div class="visit__meta">
                {inspector.map(|name| view! { <span class="visit__who">{name}</span> })}
                <span>{point.kind.label()}</span>
                {point.title.map(|title| view! { <span>{title}</span> })}
            </div>
        </li>
    }
}

#[component]
pub fn VisitsPage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Выезды")]);
    // Выбранный день. Пусто — «сегодня» прототипа: его знает сервер, часы компьютера не нужны.
    let day = RwSignal::new(None::<NaiveDate>);
    let all = RwSignal::new(false);
    let visits = use_query(
        move || (day.get(), (!all.get()).then(|| app.inspector.get())),
        |(day, inspector)| async move {
            let query = VisitsQuery { day, inspector, ..Default::default() };
            let resp = api::get_with::<VisitsResponse, _>("/api/visits", &query).await?;
            Ok(Loaded { mine: inspector.is_some(), resp })
        },
    );
    // Пока ответа нет, сцена пустая: карта показывает город.
    let scene = Memo::new(move |_| visits.data.with(|d| d.as_ref().map(|v| scene_of(v, |id| app.inspector_name(id))).unwrap_or_default()));
    let route = Memo::new(move |_| scene.with(route_url));

    let list = move || {
        visits.data.get().map(|v| {
            if v.resp.points.is_empty() {
                return view! {
                    <section class="card">
                        <EmptyState>
                            <div>
                                <p class="secondary">{if v.mine { "На этот день у вас выездов нет" } else { "На этот день выездов нет" }}</p>
                                <p>"Выезд появится здесь, когда по обращению назначат проверку или подойдёт срок проверки предписания."</p>
                            </div>
                        </EmptyState>
                    </section>
                }
                .into_any();
            }
            let mine = v.mine;
            let rows = v.resp.points.into_iter().enumerate().map(|(i, point)| {
                let inspector = point.inspector.filter(|_| !mine).map(|id| app.inspector_name(id));
                view! { <VisitRow n={i + 1} point=point inspector=inspector/> }
            });
            view! {
                <section class="card" aria-label="Выезды в порядке объезда">
                    <ol class="rows">{rows.collect_view()}</ol>
                    {v.resp.note.map(|note| view! { <div class="card__foot"><span class="card__note">{note}</span></div> })}
                </section>
            }
            .into_any()
        })
    };

    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Выезды"</h1>
                    <p class="page__sub">
                        {move || visits.data.with(|d| d.as_ref().map(|v| summary(v, app.today()))).unwrap_or_else(|| "\u{a0}".to_string())}
                    </p>
                </div>
                <span class="spacer"></span>
                <Show when=move || day.get().is_some()>
                    <button class="btn btn--ghost" on:click=move |_| day.set(None)>"Сегодня"</button>
                </Show>
                <input
                    class="input visits__date"
                    type="date"
                    aria-label="День выездов"
                    prop:value=move || day.get().or_else(|| app.today()).map(|d| d.to_string()).unwrap_or_default()
                    on:change=move |e| {
                        // Недописанную дату пропускаем: пока человек печатает год, поле отдаёт «0002-11-17».
                        let picked = event_target_value(&e).parse::<NaiveDate>().ok().filter(|d| (2000..2100).contains(&d.year()));
                        if let Some(d) = picked {
                            day.set(Some(d).filter(|d| app.today() != Some(*d)));
                        }
                    }
                />
                <div class="segmented" role="group" aria-label="Чьи выезды">
                    <button aria-pressed=move || (!all.get()).to_string() on:click=move |_| all.set(false)>"Мои"</button>
                    <button aria-pressed=move || all.get().to_string() on:click=move |_| all.set(true)>"Все"</button>
                </div>
            </div>

            <div class="visits">
                <div class="vstack" class:is-stale=move || visits.loading.get() && visits.data.with(Option::is_some)>
                    {move || visits.error.get().map(|e| view! { <ErrorBox message=e.message/> })}
                    {move || visits.first_load().then(|| view! { <Loading/> })}
                    {list}
                </div>
                <div class="visits__side">
                    <RouteMap scene=scene/>
                    <div class="visits__under">
                        {move || route.get().map(|url| view! {
                            <a class="btn btn--primary" href=url target="_blank" rel="noopener noreferrer" title="Откроется в новой вкладке">
                                <Icon name="external-link"/>"Открыть маршрут в Яндекс Картах"
                            </a>
                        })}
                        <div class="visits__notes">
                            {move || visits.data.with(|d| d.as_ref().map(|v| {
                                let on_map = scene.with(|s| !s.stops.is_empty());
                                let line = scene.with(|s| s.line);
                                view! {
                                    {line.then(|| view! { <p>"Линия соединяет адреса по прямой, дорог она не учитывает."</p> })}
                                    {(line && v.resp.start_default).then(|| view! { <p>"Точка старта не задана: маршрут считается от центра города."</p> })}
                                    {(!v.mine && on_map).then(|| view! { <p>"Это выезды разных специалистов, поэтому общий маршрут не строится."</p> })}
                                }
                            }))}
                        </div>
                    </div>
                </div>
            </div>
        </main>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dto::{LatLon, VisitKind};

    fn point(lat: Option<f64>, lon: Option<f64>, inspector: InspectorId) -> VisitPoint {
        VisitPoint {
            kind: VisitKind::PrescriptionCheck,
            title: Some("Отопление".into()),
            prescription_id: Some("ДЕМО-0001".into()),
            appeal_id: None,
            house_id: 1,
            address: Some("ул. Земельная, д. 4А".into()),
            lat,
            lon,
            demo: Some(true),
            inspector: Some(inspector),
        }
    }

    fn loaded(mine: bool, points: Vec<VisitPoint>, day: NaiveDate) -> Loaded {
        let ordered = !points.is_empty();
        Loaded {
            mine,
            resp: VisitsResponse {
                day,
                ordered,
                km_straight: ordered.then_some(19.4),
                points,
                start: Some(LatLon { lat: 54.7195, lon: 20.4985 }),
                start_default: true,
                note: None,
            },
        }
    }

    #[test]
    fn summary_line() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let six = (0..6).map(|_| point(Some(54.73), Some(20.51), 1)).collect::<Vec<_>>();
        assert_eq!(summary(&loaded(true, six.clone(), today), Some(today)), "6 выездов на сегодня, 17 ноября · около 19\u{a0}км по прямой");
        let next = today.succ_opt().unwrap();
        assert_eq!(summary(&loaded(false, six[..2].to_vec(), next), Some(today)), "2 выезда отдела на 18 ноября");
        assert_eq!(summary(&loaded(true, vec![], today), Some(today)), "На сегодня, 17 ноября, выездов нет");
        assert_eq!(summary(&loaded(true, vec![], next), Some(today)), "На 18 ноября выездов нет");
        let other_year = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
        assert_eq!(summary(&loaded(true, vec![], other_year), Some(today)), "На 05.01.2027 выездов нет");
        assert_eq!(length_text(0.4), "меньше километра по прямой");
    }

    #[test]
    fn scene_and_route() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let points = vec![point(Some(54.73), Some(20.51), 1), point(Some(54.75), Some(20.47), 2), point(None, None, 1)];
        let name = |id: InspectorId| format!("Инспектор {id}");

        let mine = scene_of(&loaded(true, points.clone(), day), name);
        assert_eq!(mine.stops.iter().map(|s| s.n).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(mine.stops[0].label, "1. ул. Земельная, д. 4А");
        assert!(mine.line && mine.start.is_some());
        assert_eq!(route_url(&mine).as_deref(), Some("https://yandex.ru/maps/?rtext=54.7195,20.4985~54.73,20.51~54.75,20.47~54.7195,20.4985&rtt=auto"));

        // у отдела общего маршрута нет: ни линии, ни старта, ни ссылки; в подсказке метки — чей выезд
        let everyone = scene_of(&loaded(false, points, day), name);
        assert_eq!(everyone.stops.len(), 2);
        assert_eq!(everyone.stops[1].label, "2. ул. Земельная, д. 4А · Инспектор 2");
        assert!(!everyone.line && everyone.start.is_none());
        assert_eq!(route_url(&everyone), None);

        // день без выездов: карта города
        assert_eq!(scene_of(&loaded(true, vec![], day), name), Scene::default());
    }
}
