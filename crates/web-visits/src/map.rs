//! Карта выездов. Сами карты — библиотеки на JavaScript (Яндекс Карты и Leaflet), ими управляет `js/routemap.js`;
//! здесь — привязка к нему и блок, который держит карту, пока открыт экран.
use dto::LatLon;
use inspector_web_ui::ctx::Theme;
use inspector_web_ui::prelude::*;
use leptos::html;
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// Точка выезда на карте. `n` — номер в списке слева, `label` — подсказка при наведении.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stop {
    pub lat: f64,
    pub lon: f64,
    pub n: usize,
    pub label: String,
    /// Срочный выезд: метка красная.
    pub urgent: bool,
}

/// Что нарисовать: старт (если есть маршрут), точки по порядку и нужна ли линия объезда.
/// Без точек карта показывает город.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Scene {
    pub start: Option<LatLon>,
    pub stops: Vec<Stop>,
    pub line: bool,
    /// Линия возвращается в точку старта.
    pub round_trip: bool,
}

#[wasm_bindgen]
extern "C" {
    /// Карта, которую создал `routemap.js`: её можно перерисовать и убрать.
    type MapHandle;

    #[wasm_bindgen(js_namespace = InspectorRouteMap, js_name = create, catch)]
    fn create_map(element: &web_sys::HtmlElement, options: &JsValue) -> Result<MapHandle, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn draw(this: &MapHandle, scene: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn destroy(this: &MapHandle) -> Result<(), JsValue>;
}

/// Карта на экране: ручка и обработчик «карту показать не удалось», который должен жить столько же.
struct Live {
    handle: MapHandle,
    _on_fail: Closure<dyn Fn()>,
}

/// Подложка зависит от ключа Яндекса и темы: сменилось одно из двух — карта строится заново.
type Config = (Theme, Option<String>);

fn options((theme, key): &Config, on_fail: &Closure<dyn Fn()>) -> JsValue {
    let options = js_sys::Object::new();
    let set = |name: &str, value: &JsValue| {
        let _ = js_sys::Reflect::set(&options, &JsValue::from_str(name), value);
    };
    set("yandexKey", &key.as_deref().map(JsValue::from_str).unwrap_or(JsValue::NULL));
    set("theme", &JsValue::from_str(if *theme == Theme::Light { "light" } else { "dark" }));
    set("onFail", on_fail.as_ref());
    options.into()
}

fn scene_value(scene: &Scene) -> JsValue {
    serde_json::to_string(scene).ok().and_then(|json| js_sys::JSON::parse(&json).ok()).unwrap_or(JsValue::NULL)
}

/// Карта с метками и линией объезда. Создаётся один раз, при смене `scene` перерисовывается, при уходе с экрана убирается.
#[component]
pub fn RouteMap(scene: Memo<Scene>) -> impl IntoView {
    let app = use_app();
    let block = NodeRef::<html::Div>::new();
    let live = StoredValue::new_local(None::<Live>);
    let failed = RwSignal::new(false);
    // Ключ приходит вместе со справочниками. Пока их нет, карту не создаём: иначе она построилась бы дважды.
    let yandex_key = Memo::new(move |_| app.meta.data.with(|m| m.as_ref().map(|m| m.map.yandex_key.clone())));

    let remove = move || {
        if let Some(old) = live.try_update_value(Option::take).flatten() {
            let _ = old.handle.destroy();
        }
    };

    Effect::new(move |built: Option<Option<Config>>| {
        let (Some(element), Some(key)) = (block.get(), yandex_key.get()) else { return None };
        let config: Config = (app.theme.get(), key);
        let scene = scene.get();
        if built.flatten().as_ref() != Some(&config) {
            remove();
            failed.set(false);
            let on_fail = Closure::<dyn Fn()>::new(move || {
                failed.try_set(true);
            });
            match create_map(&element, &options(&config, &on_fail)) {
                Ok(handle) => live.set_value(Some(Live { handle, _on_fail: on_fail })),
                Err(_) => failed.set(true),
            }
        }
        let drawn = live.with_value(|l| l.as_ref().map(|l| l.handle.draw(&scene_value(&scene))));
        if matches!(drawn, Some(Err(_))) {
            failed.set(true);
        }
        Some(config)
    });
    on_cleanup(remove);

    view! {
        <div class="map" node_ref=block hidden=move || failed.get() role="region" aria-label="Карта выездов"></div>
        <Show when=move || failed.get()>
            <div class="map visits__nomap">
                <EmptyState>"Карту показать не удалось. Список выездов и ссылка на маршрут работают без неё."</EmptyState>
            </div>
        </Show>
    }
}
