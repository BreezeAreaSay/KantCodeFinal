//! Выезды: куда специалист едет в выбранный день, в каком порядке и как это выглядит на карте.
//! Порядок объезда и длину маршрута считает сервер; здесь — список, карта и ссылка на маршрут в Яндекс Картах.
mod map;

use chrono::{Datelike, NaiveDate};
use dto::{GeocodeQuery, InspectorId, Place, VisitPoint, VisitsQuery, VisitsResponse};
use inspector_web_ui::prelude::*;
use leptos_router::{NavigateOptions, hooks::query_signal_with_options};
use map::{RouteMap, Scene, Stop};
use serde::{Deserialize, Serialize};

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
    let urgent = v.resp.points.iter().filter(|p| p.priority == 1).count() as i64;
    if urgent > 0 {
        text.push_str(&format!(" · срочных: {urgent}"));
    }
    // длина пути имеет смысл только для одного специалиста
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
            Some(Stop { lat: p.lat?, lon: p.lon?, n, label, urgent: p.priority == 1 })
        })
        .collect();
    // Маршрут есть, только если это выезды одного специалиста и порядок посчитал сервер: иначе это был бы объезд по алфавиту.
    let route = v.mine && v.resp.ordered && !stops.is_empty();
    Scene { start: v.resp.start.filter(|_| route), stops, line: route, round_trip: v.resp.round_trip }
}

/// Ссылка на маршрут в Яндекс Картах: старт, точки по порядку и, если нужно, снова старт.
/// В `rtext` координаты идут в порядке «широта,долгота», точки разделяет «~»; `rtt=auto` — на автомобиле.
fn route_url(scene: &Scene) -> Option<String> {
    let start = scene.start.filter(|_| scene.line)?;
    let start = format!("{},{}", start.lat, start.lon);
    let mut points = vec![start.clone()];
    points.extend(scene.stops.iter().map(|s| format!("{},{}", s.lat, s.lon)));
    if scene.round_trip {
        points.push(start);
    }
    Some(format!("https://yandex.ru/maps/?rtext={}&rtt=auto", points.join("~")))
}

/// Строка списка: номер, адрес-ссылка на дом и справа номер предписания или ссылка на обращение;
/// ниже — вид выезда и суть. `inspector` — чей это выезд: открывает нижнюю строку, когда показаны выезды всего отдела.
#[component]
fn VisitRow(n: usize, point: VisitPoint, #[prop(optional_no_strip)] inspector: Option<String>) -> impl IntoView {
    let here = routes::here();
    let house = point.house_id.map(routes::house);
    let on_map = located(&point);
    let address = address(&point);
    let reason = point.priority_reason.clone().unwrap_or_default();
    let tier = match point.priority {
        1 => Some(view! { <span class="chip chip--critical" title=reason.clone()><span class="dot dot--critical"></span>"срочно"</span> }.into_any()),
        2 => Some(view! { <span class="chip chip--warning" title=reason.clone()>"раньше остальных"</span> }.into_any()),
        _ => None,
    };
    view! {
        <li class="visit">
            <span class=if on_map { "num-badge" } else { "num-badge num-badge--off" }>{n}</span>
            <div class="visit__title">
                {match house { Some(house) => view! { <A href=move || routes::with_back(&house, &here.get()) attr:class="visit__addr">{address}</A> }.into_any(), None => view! { <span class="visit__addr">{address}</span> }.into_any() }}
                {tier}
                {(!on_map).then(|| view! {
                    <span class="chip chip--outline" title="Координаты дома не найдены, на карте его нет">"нет координат"</span>
                })}
            </div>
            <div class="visit__ref">
                {point.prescription_id.map(|id| view! { <span title="Номер предписания">{id}</span>{(point.demo == Some(true)).then(|| view! { <DemoTag/> })} })}
                {point.appeal_id.map(|id| view! { <A href=move || routes::with_back(&routes::appeal(id), &here.get())>{format!("обращение №\u{a0}{id}")}</A> })}
            </div>
            <div class="visit__meta">
                {inspector.map(|name| view! { <span class="visit__who">{name}</span> })}
                <span>{point.kind.label()}</span>
                {point.priority_reason.map(|r| view! { <span>{r}</span> })}
                {point.title.map(|title| view! { <span>{title}</span> })}
            </div>
        </li>
    }
}

/// Откуда инспектор выезжает, если не из точки в настройках: запоминается в браузере.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StartPlace {
    label: String,
    lat: f64,
    lon: f64,
}

const START_KEY: &str = "visits_start";
const ROUND_KEY: &str = "visits_round_trip";

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

fn load_start() -> Option<StartPlace> {
    serde_json::from_str(&storage()?.get_item(START_KEY).ok()??).ok()
}

fn save_start(place: Option<&StartPlace>) {
    if let Some(s) = storage() {
        let _ = match place.and_then(|p| serde_json::to_string(p).ok()) {
            Some(json) => s.set_item(START_KEY, &json),
            None => s.remove_item(START_KEY),
        };
    }
}

fn load_round_trip() -> bool {
    storage().and_then(|s| s.get_item(ROUND_KEY).ok().flatten()).is_none_or(|v| v != "0")
}

fn save_round_trip(on: bool) {
    if let Some(s) = storage() {
        let _ = s.set_item(ROUND_KEY, if on { "1" } else { "0" });
    }
}

/// Блок «Откуда выезжаю»: своё место по адресу или точка по умолчанию, и возвращаться ли в неё в конце.
#[component]
fn StartPicker(start: RwSignal<Option<StartPlace>>, round_trip: RwSignal<bool>, #[prop(into)] default_label: Signal<String>) -> impl IntoView {
    let editing = RwSignal::new(false);
    let text = RwSignal::new(String::new());
    let found = RwSignal::new(None::<Result<Vec<Place>, String>>);
    let busy = RwSignal::new(false);
    let search = move || {
        let q = text.get_untracked().trim().to_string();
        if q.chars().count() < 3 || busy.get_untracked() {
            return;
        }
        busy.set(true);
        leptos::task::spawn_local(async move {
            let res = api::get_with::<Vec<Place>, _>("/api/geocode", &GeocodeQuery { q }).await.map_err(|e| e.message);
            found.try_set(Some(res));
            busy.try_set(false);
        });
    };
    let choose = move |p: Place| {
        let place = StartPlace { label: p.label, lat: p.lat, lon: p.lon };
        save_start(Some(&place));
        start.set(Some(place));
        editing.set(false);
        found.set(None);
        text.set(String::new());
    };
    // «Я здесь»: место по геолокации телефона или ноутбука. Браузер спросит разрешение; работает только по https.
    let locating = RwSignal::new(false);
    let locate_error = RwSignal::new(None::<String>);
    let locate = move |_| {
        locate_error.set(None);
        let geo = js_sys::Reflect::get(&window().navigator(), &wasm_bindgen::JsValue::from_str("geolocation")).ok().filter(|g| g.is_object());
        let Some(geo) = geo else {
            locate_error.set(Some("Браузер не умеет определять местоположение — введите адрес".into()));
            return;
        };
        let Ok(get) = js_sys::Reflect::get(&geo, &wasm_bindgen::JsValue::from_str("getCurrentPosition")).map(wasm_bindgen::JsCast::unchecked_into::<js_sys::Function>) else { return };
        locating.set(true);
        let ok = wasm_bindgen::closure::Closure::once_into_js(move |pos: wasm_bindgen::JsValue| {
            let coords = js_sys::Reflect::get(&pos, &"coords".into()).unwrap_or_default();
            let num = |k: &str| js_sys::Reflect::get(&coords, &k.into()).ok().and_then(|v| v.as_f64());
            locating.try_set(false);
            if let (Some(lat), Some(lon)) = (num("latitude"), num("longitude")) {
                let place = StartPlace { label: "Моё местоположение".into(), lat, lon };
                save_start(Some(&place));
                start.try_set(Some(place));
                editing.try_set(false);
            }
        });
        let fail = wasm_bindgen::closure::Closure::once_into_js(move |e: wasm_bindgen::JsValue| {
            let code = js_sys::Reflect::get(&e, &"code".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
            locating.try_set(false);
            locate_error.try_set(Some(if code == 1.0 {
                "Браузер не дал доступ к местоположению: разрешите его в адресной строке или введите адрес".into()
            } else {
                "Не удалось определить местоположение — введите адрес".into()
            }));
        });
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"enableHighAccuracy".into(), &true.into());
        let _ = js_sys::Reflect::set(&options, &"timeout".into(), &15000.into());
        if get.call3(&geo, &ok, &fail, &options).is_err() {
            locating.set(false);
            locate_error.set(Some("Не удалось определить местоположение — введите адрес".into()));
        }
    };
    view! {
        <section class="card start" aria-label="Откуда выезжаю">
            <div class="start__row">
                <Icon name="map-pinned" class="icon--l"/>
                <div class="start__text">
                    <div class="start__label">"Откуда выезжаю"</div>
                    <div class="start__value">{move || start.get().map(|s| s.label).unwrap_or_else(|| default_label.get())}</div>
                </div>
                {move || start.get().is_some().then(|| view! {
                    <button class="btn btn--s btn--ghost" on:click=move |_| { save_start(None); start.set(None); }>"Сбросить"</button>
                })}
                <button class="btn btn--s" disabled=move || locating.get() on:click=locate title="Определить по геолокации устройства">
                    <Icon name="map-pinned"/>{move || if locating.get() { "Определяю…" } else { "Я здесь" }}
                </button>
                <button class="btn btn--s" on:click=move |_| editing.update(|e| *e = !*e)>{move || if editing.get() { "Отмена" } else { "Изменить" }}</button>
            </div>
            {move || locate_error.get().map(|e| view! { <p class="start__hint">{e}</p> })}
            <Show when=move || editing.get()>
                <form class="start__search" on:submit=move |e| { e.prevent_default(); search(); }>
                    <input class="input" type="text" autocomplete="off" placeholder="Где вы сейчас: улица и дом, например «Ленинский проспект, 1»"
                        prop:value=move || text.get() on:input=move |e| text.set(event_target_value(&e))/>
                    <button class="btn btn--primary btn--s" type="submit" disabled=move || busy.get()>{move || if busy.get() { "Ищем…" } else { "Найти" }}</button>
                </form>
                {move || found.get().map(|res| match res {
                    Ok(list) if list.is_empty() => view! {
                        <p class="start__hint">"Ничего не нашлось. Уточните: улица и номер дома, населённый пункт, если это не Калининград."</p>
                    }.into_any(),
                    Ok(list) => view! {
                        <ul class="start__results">
                            {list.into_iter().map(|p| {
                                let label = p.label.clone();
                                view! { <li><button class="menu__item" on:click=move |_| choose(p.clone())><Icon name="map-pinned"/>{label}</button></li> }
                            }).collect_view()}
                        </ul>
                    }.into_any(),
                    Err(e) => view! { <p class="start__hint" role="alert">{e}</p> }.into_any(),
                })}
            </Show>
            <label class="check start__round">
                <input type="checkbox" prop:checked=move || round_trip.get()
                    on:change=move |e| { let on = event_target_checked(&e); save_round_trip(on); round_trip.set(on); }/>
                <span>"Вернуться в точку старта в конце"</span>
            </label>
        </section>
    }
}

#[component]
pub fn VisitsPage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Выезды")]);
    // Выбранный день. Пусто — «сегодня» прототипа: его знает сервер, часы компьютера не нужны.
    let stay = || NavigateOptions { replace: true, scroll: false, ..Default::default() };
    let (day, set_day) = query_signal_with_options::<NaiveDate>("day", stay());
    let (scope, set_scope) = query_signal_with_options::<String>("scope", stay());
    let all = Memo::new(move |_| app.inspector.get() == 0 || scope.get().as_deref() == Some("all"));
    let start = RwSignal::new(load_start());
    let round_trip = RwSignal::new(load_round_trip());
    let visits = use_query(
        move || (day.get(), (!all.get()).then(|| app.inspector.get()), start.get().map(|s| (s.lat, s.lon)), round_trip.get()),
        |(day, inspector, from, round_trip)| async move {
            let query = VisitsQuery {
                day,
                inspector,
                start_lat: from.map(|f| f.0),
                start_lon: from.map(|f| f.1),
                round_trip: Some(round_trip),
            };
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
                    <button class="btn btn--ghost" on:click=move |_| set_day.set(None)>"Сегодня"</button>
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
                            set_day.set(Some(d).filter(|d| app.today() != Some(*d)));
                        }
                    }
                />
                <div class="segmented" role="group" aria-label="Чьи выезды">
                    <button aria-pressed=move || (!all.get()).to_string() on:click=move |_| set_scope.set(None)>"Мои"</button>
                    <button aria-pressed=move || all.get().to_string() on:click=move |_| set_scope.set(Some("all".into()))>"Все"</button>
                </div>
            </div>

            <TomorrowVisits/>
            {move || (day.get().or_else(|| app.today()) == app.today()).then(|| view! { <div class="note">"Выезды на сегодня зафиксированы"</div> })}
            <div class="visits">
                <div class="vstack" class:is-stale=move || visits.loading.get() && visits.data.with(Option::is_some)>
                    <Show when=move || !all.get()>
                        <StartPicker start=start round_trip=round_trip default_label=Signal::derive(move || {
                            if visits.data.with(|d| d.as_ref().is_some_and(|v| !v.resp.start_default)) {
                                "Министерство (по умолчанию)".to_string()
                            } else {
                                "Центр Калининграда (по умолчанию)".to_string()
                            }
                        })/>
                    </Show>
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
                                    {(line && v.resp.points.iter().any(|p| p.priority < 3)).then(|| view! {
                                        <p>"Сначала срочные выезды (авария или угроза жизни), затем «нет услуги», остальные — по кратчайшему пути."</p>
                                    })}
                                    {line.then(|| view! { <p>"Линия соединяет адреса по прямой, дорог она не учитывает."</p> })}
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
            house_id: Some(1),
            address: Some("ул. Земельная, д. 4А".into()),
            lat,
            lon,
            demo: Some(true),
            inspector: Some(inspector),
            priority: 3,
            priority_reason: None,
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
                round_trip: true,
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
        let one_way = Scene { round_trip: false, ..mine.clone() };
        assert_eq!(route_url(&one_way).as_deref(), Some("https://yandex.ru/maps/?rtext=54.7195,20.4985~54.73,20.51~54.75,20.47&rtt=auto"));

        // у отдела общего маршрута нет: ни линии, ни старта, ни ссылки; в подсказке метки — чей выезд
        let everyone = scene_of(&loaded(false, points, day), name);
        assert_eq!(everyone.stops.len(), 2);
        assert_eq!(everyone.stops[1].label, "2. ул. Земельная, д. 4А · Инспектор 2");
        assert!(!everyone.line && everyone.start.is_none());
        assert_eq!(route_url(&everyone), None);

        // день без выездов: карта города
        let empty = loaded(true, vec![], day);
        assert_eq!(scene_of(&empty, name), Scene { round_trip: true, ..Scene::default() });
        let mut one_way_empty = empty;
        one_way_empty.resp.round_trip = false;
        assert_eq!(scene_of(&one_way_empty, name), Scene::default());
    }
}
