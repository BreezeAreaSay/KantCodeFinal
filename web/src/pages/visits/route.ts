// Общее для карты выездов: что рисуем, откуда стартуем и ссылка на маршрут в Яндекс Картах.

export interface LatLon { lat: number; lon: number }

/** Точка выезда на карте. n — номер в списке слева, label — подсказка при наведении. */
export interface Stop extends LatLon { n: number; label: string }

/** Что нарисовать: старт, точки по порядку и нужна ли линия объезда. */
export interface Scene { start: LatLon; stops: Stop[]; line: boolean }

/** Карта, которой управляет экран: перерисовать и убрать за собой. Подложка может быть любой. */
export interface MapHandle {
  draw(scene: Scene): void;
  destroy(): void;
}

/** Центр Калининграда: отсюда считаем маршрут, пока адрес министерства не задан. */
export const CITY_CENTER: LatLon = { lat: 54.7195, lon: 20.4985 };
/** Масштаб, при котором город виден целиком. */
export const CITY_ZOOM = 12;

/** Круг объезда: от старта по точкам и обратно. */
export function roundTrip(scene: Scene): LatLon[] {
  return [scene.start, ...scene.stops, scene.start];
}

/**
 * Ссылка на маршрут в Яндекс Картах: старт, точки по порядку, снова старт.
 * В rtext координаты идут в порядке «широта,долгота», точки разделяет «~»; rtt=auto — на автомобиле.
 */
export function yandexRouteUrl(start: LatLon, stops: LatLon[]): string {
  const rtext = [start, ...stops, start].map((p) => `${p.lat},${p.lon}`).join("~");
  return `https://yandex.ru/maps/?rtext=${rtext}&rtt=auto`;
}
