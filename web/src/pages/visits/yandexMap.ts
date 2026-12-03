// Карта Яндекса (JavaScript API 3.0). Включается, только если сервер отдал ключ в meta.map.yandex_key.
//
// НЕ ПРОВЕРЕНО: ключа при разработке не было, этот файл написан по документации и ни разу не запускался.
// Поэтому он изолирован: экран зовёт его через RouteMap и при любой ошибке здесь переходит на Leaflet.
// В этом API координаты идут в порядке «долгота, широта» — наоборот по сравнению с остальным кодом.
import { CITY_CENTER, CITY_ZOOM, roundTrip, type LatLon, type MapHandle, type Scene } from "./route";

type LngLat = [number, number];

interface YandexMap {
  addChild(child: unknown): unknown;
  removeChild(child: unknown): unknown;
  setLocation(location: { center: LngLat; zoom: number } | { bounds: [LngLat, LngLat] }): void;
  destroy(): void;
}

/** Та часть ymaps3, которой мы пользуемся. Своих типов у API в проекте нет. */
interface Ymaps3 {
  ready: Promise<unknown>;
  YMap: new (el: HTMLElement, props: { location: { center: LngLat; zoom: number } }) => YandexMap;
  YMapDefaultSchemeLayer: new () => unknown;
  YMapDefaultFeaturesLayer: new () => unknown;
  YMapMarker: new (props: { coordinates: LngLat; zIndex?: number }, el: HTMLElement) => unknown;
  YMapFeature: new (props: {
    geometry: { type: "LineString"; coordinates: LngLat[] };
    style: { stroke: { color: string; width: number }[] };
  }) => unknown;
}

declare global {
  interface Window { ymaps3?: Ymaps3 }
}

const LOAD_TIMEOUT_MS = 10_000;
const LINE_WIDTH = 3;
/** Запас по краям при подгонке карты под маршрут: доля от размера маршрута. */
const FIT_MARGIN = 0.15;
/** Наименьший запас в градусах, чтобы одна точка не давала карту с нулевым охватом. */
const FIT_MIN_SPAN = 0.005;

let loading: Promise<Ymaps3> | null = null;

/**
 * Загружает скрипт API один раз на всё время работы страницы. Неудача тоже запоминается:
 * повторно не пробуем, экран остаётся на Leaflet до перезагрузки.
 */
export function loadYandex(key: string): Promise<Ymaps3> {
  if (!loading) {
    loading = new Promise<Ymaps3>((resolve, reject) => {
      const timer = window.setTimeout(() => reject(new Error("Карта Яндекса не загрузилась за отведённое время")), LOAD_TIMEOUT_MS);
      const done = (api: Ymaps3) => { window.clearTimeout(timer); resolve(api); };
      const fail = (reason: unknown) => { window.clearTimeout(timer); reject(reason instanceof Error ? reason : new Error("Карта Яндекса не загрузилась")); };
      const script = document.createElement("script");
      script.src = `https://api-maps.yandex.ru/v3/?apikey=${encodeURIComponent(key)}&lang=ru_RU`;
      script.async = true;
      script.onerror = () => fail(null);
      script.onload = () => {
        const api = window.ymaps3;
        if (!api) { fail(null); return; }
        Promise.resolve(api.ready).then(() => done(api), fail);
      };
      document.head.appendChild(script);
    });
  }
  return loading;
}

const toLngLat = (p: LatLon): LngLat => [p.lon, p.lat];

/** Прямоугольник вокруг точек с запасом: углы «юго-запад» и «северо-восток». */
function paddedBounds(points: LatLon[]): [LngLat, LngLat] {
  const lats = points.map((p) => p.lat);
  const lons = points.map((p) => p.lon);
  const [south, north, west, east] = [Math.min(...lats), Math.max(...lats), Math.min(...lons), Math.max(...lons)];
  const dLat = Math.max((north - south) * FIT_MARGIN, FIT_MIN_SPAN);
  const dLon = Math.max((east - west) * FIT_MARGIN, FIT_MIN_SPAN);
  return [[west - dLon, south - dLat], [east + dLon, north + dLat]];
}

/** Метка — обычный блок с теми же классами, что и на Leaflet (оформление в visits.css). */
function pin(text: string, className: string, title: string): HTMLElement {
  const el = document.createElement("div");
  el.className = className;
  el.textContent = text;
  el.title = title;
  return el;
}

export function createYandexMap(api: Ymaps3, el: HTMLElement): MapHandle {
  const map = new api.YMap(el, { location: { center: toLngLat(CITY_CENTER), zoom: CITY_ZOOM } });
  map.addChild(new api.YMapDefaultSchemeLayer());
  map.addChild(new api.YMapDefaultFeaturesLayer());
  // Цвет линии — тот же, что у меток: берём из переменных оформления, а не пишем в коде.
  const lineColor = getComputedStyle(el).getPropertyValue("--accent").trim();
  let drawn: unknown[] = [];
  let alive = true;

  return {
    draw(scene: Scene) {
      if (!alive) return;
      for (const child of drawn) map.removeChild(child);
      drawn = [];
      const add = (child: unknown) => { map.addChild(child); drawn.push(child); };
      const path = roundTrip(scene);
      if (scene.line && scene.stops.length > 0) {
        add(new api.YMapFeature({
          geometry: { type: "LineString", coordinates: path.map(toLngLat) },
          style: { stroke: [{ color: lineColor, width: LINE_WIDTH }] },
        }));
      }
      add(new api.YMapMarker({ coordinates: toLngLat(scene.start) }, pin("Старт", "visits__pin visits__pin--start", "Точка старта")));
      for (const s of scene.stops) {
        add(new api.YMapMarker({ coordinates: toLngLat(s) }, pin(String(s.n), "visits__pin", s.label)));
      }
      map.setLocation(scene.stops.length > 0 ? { bounds: paddedBounds(path) } : { center: toLngLat(scene.start), zoom: CITY_ZOOM });
    },
    destroy() {
      if (!alive) return;
      alive = false;
      map.destroy();
    },
  };
}
