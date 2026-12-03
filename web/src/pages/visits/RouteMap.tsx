// Карта выездов. Выбирает подложку: Яндекс, если сервер отдал ключ, иначе Leaflet с OpenStreetMap.
// При любой ошибке Яндекса переходит на Leaflet; если не вышло и с ним — говорит об этом словами.
import { useEffect, useRef, useState } from "react";
import { Empty } from "../../ui";
import { createLeafletMap } from "./leafletMap";
import type { MapHandle, Scene } from "./route";
import { createYandexMap, loadYandex } from "./yandexMap";

export function RouteMap({ scene, yandexKey }: { scene: Scene; yandexKey: string | null }) {
  const [yandexFailed, setYandexFailed] = useState(false);
  const [broken, setBroken] = useState(false);
  const [handle, setHandle] = useState<MapHandle | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const provider = yandexKey && !yandexFailed ? "yandex" : "osm";

  // Карта живёт, пока открыт экран: создаётся один раз на подложку и убирается при уходе со страницы.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let cancelled = false;
    let created: MapHandle | null = null;
    const use = (h: MapHandle) => { created = h; setHandle(h); };
    if (provider === "yandex" && yandexKey) {
      loadYandex(yandexKey)
        .then((api) => { if (!cancelled) use(createYandexMap(api, el)); })
        .catch(() => { if (!cancelled) setYandexFailed(true); });
    } else {
      try {
        use(createLeafletMap(el));
      } catch {
        setBroken(true);
      }
    }
    return () => {
      cancelled = true;
      setHandle(null);
      try {
        created?.destroy();
      } catch {
        /* карта уже разобрана — убирать нечего */
      }
    };
  }, [provider, yandexKey]);

  // Смена даты или списка: метки и линия рисуются заново на той же карте.
  useEffect(() => {
    if (!handle) return;
    try {
      handle.draw(scene);
    } catch {
      if (provider === "yandex") setYandexFailed(true);
      else setBroken(true);
    }
  }, [handle, scene, provider]);

  if (broken) return <div className="visits__map visits__map--off"><Empty>Карту показать не удалось. Список выездов и ссылка на маршрут работают без неё.</Empty></div>;
  // key: у каждой подложки свой блок, чтобы Leaflet не достались остатки карты Яндекса.
  return <div key={provider} ref={box} className="visits__map" role="region" aria-label="Карта выездов" />;
}
