// Карта на Leaflet с подложкой OpenStreetMap: работает без ключа, это основной вариант.
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import { CITY_CENTER, CITY_ZOOM, roundTrip, type MapHandle, type Scene } from "./route";

const TILES = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
// Подпись об авторстве обязательна по условиям OpenStreetMap.
const ATTRIBUTION = '© участники <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">OpenStreetMap</a>';
const LIBRARY = '<a href="https://leafletjs.com" target="_blank" rel="noopener noreferrer">Leaflet</a>';
/** Поля вокруг маршрута в пикселях, чтобы метки не прилипали к краю карты. */
const FIT_PADDING: [number, number] = [40, 40];
const FIT_MAX_ZOOM = 16;

/**
 * Метка с подписью. Стандартные картинки-метки Leaflet в сборке не находятся, поэтому метка — обычный блок,
 * оформленный в visits.css. Размер и сдвиг к центру тоже там: iconSize нарочно не задан.
 */
function pin(text: string, className: string): L.DivIcon {
  return L.divIcon({ className, html: text, iconSize: undefined });
}

export function createLeafletMap(el: HTMLElement): MapHandle {
  const map = L.map(el, { center: [CITY_CENTER.lat, CITY_CENTER.lon], zoom: CITY_ZOOM });
  map.attributionControl.setPrefix(LIBRARY);
  L.tileLayer(TILES, { maxZoom: 19, attribution: ATTRIBUTION }).addTo(map);
  const layer = L.layerGroup().addTo(map);
  // Ширина карты меняется не только вместе с окном (например, когда появляется полоса прокрутки).
  const watcher = new ResizeObserver(() => map.invalidateSize());
  watcher.observe(el);
  let alive = true;

  return {
    draw(scene: Scene) {
      if (!alive) return;
      layer.clearLayers();
      const path = roundTrip(scene).map((p): L.LatLngTuple => [p.lat, p.lon]);
      if (scene.line && scene.stops.length > 0) {
        L.polyline(path, { className: "visits__route", interactive: false }).addTo(layer);
      }
      L.marker([scene.start.lat, scene.start.lon], {
        icon: pin("Старт", "visits__pin visits__pin--start"), title: "Точка старта", keyboard: false, zIndexOffset: -1000,
      }).addTo(layer);
      for (const s of scene.stops) {
        L.marker([s.lat, s.lon], { icon: pin(String(s.n), "visits__pin"), title: s.label, keyboard: false }).addTo(layer);
      }
      if (scene.stops.length > 0) map.fitBounds(L.latLngBounds(path), { padding: FIT_PADDING, maxZoom: FIT_MAX_ZOOM, animate: false });
      else map.setView([scene.start.lat, scene.start.lon], CITY_ZOOM, { animate: false });
    },
    destroy() {
      if (!alive) return;
      alive = false;
      watcher.disconnect();
      map.remove();
    },
  };
}
