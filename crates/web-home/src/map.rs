//! Карта «Моего дня»: привязка к `js/homemap.js` (Leaflet) и блок, который держит карту, пока открыт экран.
use inspector_web_ui::prelude::*;
use leptos::html;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

/// Обращение на карте. `n` — номер дела в плане, если оно там есть; `step` и `action` — шаг и кнопка этого дела.
/// Остальное — для карточки, которая открывается по нажатию.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dot {
    pub lat: f64,
    pub lon: f64,
    pub severity: u8,
    pub n: Option<usize>,
    pub done: bool,
    pub title: String,
    pub address: String,
    /// Подпись и необязательная подсказка разделены U+001F; карта отдела передаёт только подпись.
    pub due: String,
    pub due_class: String,
    pub href: String,
    pub step: String,
    pub action: String,
    /// Кто ведёт обращение: показывается в карточке, если не пусто (на карте администратора).
    pub who: String,
}

/// Горячий дом: кольцо; `show` — подписать на карте (только у первого, чтобы не загромождать).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ring {
    pub id: i64,
    pub lat: f64,
    pub lon: f64,
    pub label: String,
    pub show: bool,
    pub title: String,
    pub text: String,
    pub href: String,
}

/// Что показывать: по тяжести и кольца горячих домов. Меняется нажатием на легенду.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub crit: bool,
    pub ser: bool,
    pub calm: bool,
    pub sig: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { crit: true, ser: true, calm: true, sig: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Scene {
    pub points: Vec<Dot>,
    pub signals: Vec<Ring>,
    /// Что дописать к «N обращений по этому дому» в карточке; `None` — про общий запрос в УК (для инспектора).
    pub group_note: Option<String>,
}

/// Центр Калининграда и «город» в градусах — как в `homemap.js`: точки дальше карта не показывает.
const CENTER: (f64, f64) = (54.715, 20.49);
const CITY: f64 = 0.12;

/// Сколько точек за пределами города.
pub fn outside(scene: &Scene) -> usize {
    scene.points.iter().filter(|p| (p.lat - CENTER.0).abs() >= CITY || (p.lon - CENTER.1).abs() >= CITY * 1.8).count()
}

/// Кнопка легенды: нажатие прячет или показывает этот вид меток.
pub fn legend_button(filter: RwSignal<Filter>, class: &'static str, label: &'static str, pick: fn(&mut Filter) -> &mut bool) -> impl IntoView {
    let on = move || {
        let mut f = filter.get();
        *pick(&mut f)
    };
    view! {
        <button class="mapcard__chip" class:is-off=move || !on() aria-pressed=move || on().to_string()
            title="Показать или скрыть на карте"
            on:click=move |_| filter.update(|f| { let v = pick(f); *v = !*v; })>
            <i class=class></i>{label}
        </button>
    }
}

#[wasm_bindgen]
extern "C" {
    type MapHandle;

    #[wasm_bindgen(js_namespace = InspectorHomeMap, js_name = create, catch)]
    fn create_map(element: &web_sys::HtmlElement, options: &JsValue) -> Result<MapHandle, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn draw(this: &MapHandle, scene: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn highlight(this: &MapHandle, n: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn filter(this: &MapHandle, show: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch, js_name = showAll)]
    fn show_all(this: &MapHandle, on: bool) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn destroy(this: &MapHandle) -> Result<(), JsValue>;
}

struct Live {
    handle: MapHandle,
    _on_fail: Closure<dyn Fn()>,
}

fn to_js<T: Serialize>(value: &T) -> JsValue {
    serde_json::to_string(value).ok().and_then(|json| js_sys::JSON::parse(&json).ok()).unwrap_or(JsValue::NULL)
}

/// Карта создаётся один раз, при новых данных перерисовывается, `hl` подсвечивает дело из плана.
#[component]
pub fn HomeMap(
    scene: Memo<Scene>,
    hl: RwSignal<Option<usize>>,
    filter: RwSignal<Filter>,
    all: RwSignal<bool>,
    /// Подпись области карты для чтения с экрана.
    #[prop(default = "Мои обращения на карте")]
    label: &'static str,
) -> impl IntoView {
    let block = NodeRef::<html::Div>::new();
    let live = StoredValue::new_local(None::<Live>);
    let failed = RwSignal::new(false);

    Effect::new(move |_| {
        let Some(element) = block.get() else { return };
        if live.with_value(Option::is_none) {
            let on_fail = Closure::<dyn Fn()>::new(move || {
                failed.try_set(true);
            });
            let options = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&options, &JsValue::from_str("onFail"), on_fail.as_ref());
            match create_map(&element, &options) {
                Ok(handle) => live.set_value(Some(Live { handle, _on_fail: on_fail })),
                Err(_) => failed.set(true),
            }
        }
        let scene = scene.get();
        live.with_value(|l| {
            if let Some(l) = l {
                let _ = l.handle.draw(&to_js(&scene));
            }
        });
    });
    Effect::new(move |_| {
        let n = hl.get();
        live.with_value(|l| {
            if let Some(l) = l {
                let _ = l.handle.highlight(&n.map(|n| JsValue::from_f64(n as f64)).unwrap_or(JsValue::NULL));
            }
        });
    });
    Effect::new(move |_| {
        let f = filter.get();
        live.with_value(|l| {
            if let Some(l) = l {
                let _ = l.handle.filter(&to_js(&f));
            }
        });
    });
    Effect::new(move |_| {
        let on = all.get();
        live.with_value(|l| {
            if let Some(l) = l {
                let _ = l.handle.show_all(on);
            }
        });
    });
    on_cleanup(move || {
        if let Some(old) = live.try_update_value(Option::take).flatten() {
            let _ = old.handle.destroy();
        }
    });

    view! {
        // сама карта — внутри блока `.map`: так на неё действует оформление Leaflet из visits.css
        <div class="map home__map" hidden=move || failed.get() role="region" aria-label=label>
            <div class="home__leaflet" node_ref=block></div>
        </div>
        <Show when=move || failed.get()>
            <div class="home__nomap"><EmptyState>"Карту показать не удалось. План дня работает без неё."</EmptyState></div>
        </Show>
    }
}
