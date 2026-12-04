// Карта выездов: прослойка между экраном «Выезды» (Rust) и библиотеками карт. Обычный скрипт, сборка не нужна.
//
//   var map = window.InspectorRouteMap.create(element, options);   // карта появится в element, когда загрузится
//   map.draw(scene);                                               // нарисовать метки и линию заново на той же карте
//   map.destroy();                                                 // убрать карту за собой
//
//   options: { yandexKey: строка или null, theme: "dark" | "light", onFail: функция — карту показать не удалось }
//   scene:   { start: {lat, lon} или null, stops: [{lat, lon, n, label, urgent}], line: рисовать ли линию объезда,
//              round_trip: возвращается ли линия в точку старта }
//
// Подложка: с ключом — карта Яндекса (JavaScript API 3.0), без ключа или при любой её неудаче — Leaflet с OpenStreetMap.
// Неудача Яндекса запоминается до перезагрузки страницы: на каждой перерисовке заново не пробуем.
// Leaflet подгружается только при первом создании карты, остальные экраны его не грузят.
(function () {
  "use strict";

  /** Центр Калининграда: его показываем, пока рисовать нечего. */
  var CITY_CENTER = { lat: 54.7195, lon: 20.4985 };
  /** Масштаб, при котором город виден целиком. */
  var CITY_ZOOM = 12;

  /** Путь объезда: от старта по точкам и, если нужно, обратно. Без старта — только точки. */
  function roundTrip(scene) {
    if (!scene.start) return scene.stops.slice();
    return [scene.start].concat(scene.stops, scene.round_trip === false ? [] : [scene.start]);
  }

  function hasLine(scene) {
    return Boolean(scene.line && scene.start && scene.stops.length > 0);
  }

  function loadScript(src) {
    return new Promise(function (resolve, reject) {
      var script = document.createElement("script");
      script.src = src;
      script.async = true;
      script.onload = function () { resolve(); };
      script.onerror = function () { script.remove(); reject(new Error("Не загрузился скрипт " + src)); };
      document.head.appendChild(script);
    });
  }

  function loadStyle(href) {
    return new Promise(function (resolve, reject) {
      var link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = href;
      link.onload = function () { resolve(); };
      link.onerror = function () { link.remove(); reject(new Error("Не загрузились стили " + href)); };
      document.head.appendChild(link);
    });
  }

  // ---------- Leaflet и OpenStreetMap: работает без ключа ----------

  var LEAFLET_JS = "/vendor/leaflet/leaflet.js";
  var LEAFLET_CSS = "/vendor/leaflet/leaflet.css";
  var TILES = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
  // Подпись об авторстве обязательна по условиям OpenStreetMap.
  var ATTRIBUTION = '© участники <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">OpenStreetMap</a>';
  var LIBRARY = '<a href="https://leafletjs.com" target="_blank" rel="noopener noreferrer">Leaflet</a>';
  /** Поля вокруг маршрута в пикселях, чтобы метки не прилипали к краю карты. */
  var FIT_PADDING = [40, 40];
  var FIT_MAX_ZOOM = 16;

  var leafletLoading = null;

  /** Подключает Leaflet один раз. Если не вышло, следующая карта попробует снова: файлы лежат на нашем же сервере. */
  function loadLeaflet() {
    if (!leafletLoading) {
      leafletLoading = Promise.all([loadStyle(LEAFLET_CSS), window.L ? Promise.resolve() : loadScript(LEAFLET_JS)]).then(function () {
        if (!window.L) throw new Error("Leaflet не загрузился");
        return window.L;
      });
      leafletLoading.catch(function () { leafletLoading = null; });
    }
    return leafletLoading;
  }

  function leafletMap(L, el) {
    // Метка — обычный блок с классами из app.css. Размер и сдвиг к центру заданы там же, поэтому iconSize пуст.
    function pin(text, className) {
      return L.divIcon({ className: className, html: text, iconSize: null });
    }

    var map = L.map(el, { center: [CITY_CENTER.lat, CITY_CENTER.lon], zoom: CITY_ZOOM });
    map.attributionControl.setPrefix(LIBRARY);
    L.tileLayer(TILES, { maxZoom: 19, attribution: ATTRIBUTION }).addTo(map);
    var layer = L.layerGroup().addTo(map);
    // Ширина карты меняется не только вместе с окном (например, когда появляется полоса прокрутки).
    var watcher = typeof ResizeObserver === "function" ? new ResizeObserver(function () { map.invalidateSize(); }) : null;
    if (watcher) watcher.observe(el);

    return {
      kind: "osm",
      draw: function (scene) {
        layer.clearLayers();
        var path = roundTrip(scene).map(function (p) { return [p.lat, p.lon]; });
        if (hasLine(scene)) {
          L.polyline(path, { className: "route-line", interactive: false }).addTo(layer);
        }
        if (scene.start) {
          L.marker([scene.start.lat, scene.start.lon], {
            icon: pin("Старт", "pin pin--start"), title: "Точка старта", keyboard: false, zIndexOffset: -1000,
          }).addTo(layer);
        }
        scene.stops.forEach(function (s) {
          L.marker([s.lat, s.lon], { icon: pin(String(s.n), s.urgent ? "pin pin--urgent" : "pin"), title: s.label, keyboard: false }).addTo(layer);
        });
        if (scene.stops.length > 0) {
          map.fitBounds(L.latLngBounds(path), { padding: FIT_PADDING, maxZoom: FIT_MAX_ZOOM, animate: false });
        } else {
          var center = scene.start || CITY_CENTER;
          map.setView([center.lat, center.lon], CITY_ZOOM, { animate: false });
        }
      },
      destroy: function () {
        if (watcher) watcher.disconnect();
        map.remove();
      },
    };
  }

  // ---------- Карта Яндекса (JavaScript API 3.0) ----------
  // В этом API координаты идут в порядке «долгота, широта» — наоборот по сравнению с остальным кодом.

  var YANDEX_TIMEOUT_MS = 10000;
  var YANDEX_LINE_WIDTH = 4;
  /** Запас по краям при подгонке карты под маршрут: доля от размера маршрута. */
  var FIT_MARGIN = 0.15;
  /** Наименьший запас в градусах, чтобы одна точка не давала карту с нулевым охватом. */
  var FIT_MIN_SPAN = 0.005;

  var yandexLoading = null;
  /** API загрузился, но карта не построилась или не нарисовалась: до перезагрузки страницы остаёмся на Leaflet. */
  var yandexBroken = false;

  /** Загружает API один раз на всё время работы страницы. Неудача тоже запоминается: повторно не пробуем. */
  function loadYandex(key) {
    if (!yandexLoading) {
      yandexLoading = new Promise(function (resolve, reject) {
        var timer = window.setTimeout(function () { reject(new Error("Карта Яндекса не загрузилась за отведённое время")); }, YANDEX_TIMEOUT_MS);
        function done(api) { window.clearTimeout(timer); resolve(api); }
        function fail(reason) { window.clearTimeout(timer); reject(reason instanceof Error ? reason : new Error("Карта Яндекса не загрузилась")); }
        loadScript("https://api-maps.yandex.ru/v3/?apikey=" + encodeURIComponent(key) + "&lang=ru_RU").then(function () {
          var api = window.ymaps3;
          if (!api) { fail(null); return; }
          Promise.resolve(api.ready).then(function () { done(api); }, fail);
        }, fail);
      });
      // Отказ обрабатывает тот, кто ждёт карту; эта строка только не даёт браузеру считать его необработанным.
      yandexLoading.catch(function () {});
    }
    return yandexLoading;
  }

  function toLngLat(p) {
    return [p.lon, p.lat];
  }

  /** Прямоугольник вокруг точек с запасом: углы «юго-запад» и «северо-восток». */
  function paddedBounds(points) {
    var lats = points.map(function (p) { return p.lat; });
    var lons = points.map(function (p) { return p.lon; });
    var south = Math.min.apply(null, lats), north = Math.max.apply(null, lats);
    var west = Math.min.apply(null, lons), east = Math.max.apply(null, lons);
    var dLat = Math.max((north - south) * FIT_MARGIN, FIT_MIN_SPAN);
    var dLon = Math.max((east - west) * FIT_MARGIN, FIT_MIN_SPAN);
    return [[west - dLon, south - dLat], [east + dLon, north + dLat]];
  }

  function yandexMap(api, el, theme) {
    // Метка — свой блок с теми же классами, что и на Leaflet.
    function pin(text, className, title) {
      var node = document.createElement("div");
      node.className = className;
      node.textContent = text;
      node.title = title;
      return node;
    }

    var map = new api.YMap(el, { location: { center: toLngLat(CITY_CENTER), zoom: CITY_ZOOM }, theme: theme });
    map.addChild(new api.YMapDefaultSchemeLayer({ theme: theme }));
    map.addChild(new api.YMapDefaultFeaturesLayer());
    var drawn = [];

    return {
      kind: "yandex",
      draw: function (scene) {
        drawn.forEach(function (child) { map.removeChild(child); });
        drawn = [];
        function add(child) { map.addChild(child); drawn.push(child); }
        var path = roundTrip(scene);
        if (hasLine(scene)) {
          // Цвет линии — тот же, что у меток: берём из переменных оформления, а не пишем в коде.
          var color = getComputedStyle(el).getPropertyValue("--accent").trim() || "#3987e5";
          add(new api.YMapFeature({
            geometry: { type: "LineString", coordinates: path.map(toLngLat) },
            style: { stroke: [{ color: color, width: YANDEX_LINE_WIDTH }] },
          }));
        }
        if (scene.start) {
          add(new api.YMapMarker({ coordinates: toLngLat(scene.start), zIndex: 0 }, pin("Старт", "pin pin--start", "Точка старта")));
        }
        scene.stops.forEach(function (s) {
          add(new api.YMapMarker({ coordinates: toLngLat(s), zIndex: s.urgent ? 2 : 1 }, pin(String(s.n), s.urgent ? "pin pin--urgent" : "pin", s.label)));
        });
        map.setLocation(scene.stops.length > 0
          ? { bounds: paddedBounds(path) }
          : { center: toLngLat(scene.start || CITY_CENTER), zoom: CITY_ZOOM });
      },
      destroy: function () {
        map.destroy();
      },
    };
  }

  // ---------- общая часть ----------

  function create(element, options) {
    options = options || {};
    var theme = options.theme === "light" ? "light" : "dark";
    var alive = true;
    var impl = null;   // подложка, которая сейчас на экране
    var box = null;    // её блок внутри element: у каждой подложки свой, чтобы Leaflet не достались остатки карты Яндекса
    var scene = null;  // что рисовать: запоминаем, потому что подложка появляется не сразу

    function clear() {
      if (impl) {
        try { impl.destroy(); } catch (e) { /* карта уже разобрана — убирать нечего */ }
        impl = null;
      }
      if (box) { box.remove(); box = null; }
    }

    function mount(make) {
      clear();
      box = document.createElement("div");
      box.style.cssText = "width:100%;height:100%";
      element.appendChild(box);
      impl = make(box);
      if (scene) impl.draw(scene);
    }

    function fail() {
      clear();
      if (alive && typeof options.onFail === "function") options.onFail();
    }

    function useLeaflet() {
      clear();
      loadLeaflet().then(function (L) {
        if (!alive) return;
        try { mount(function (el) { return leafletMap(L, el); }); } catch (e) { fail(); }
      }, function () { if (alive) fail(); });
    }

    function useYandex(key) {
      loadYandex(key).then(function (api) {
        if (!alive) return;
        try {
          mount(function (el) { return yandexMap(api, el, theme); });
        } catch (e) {
          yandexBroken = true;
          useLeaflet();
        }
      }, function () { if (alive) useLeaflet(); });
    }

    if (options.yandexKey && !yandexBroken) useYandex(options.yandexKey);
    else useLeaflet();

    return {
      draw: function (next) {
        if (!alive) return;
        scene = next;
        if (!impl) return;
        try {
          impl.draw(scene);
        } catch (e) {
          if (impl.kind === "yandex") { yandexBroken = true; useLeaflet(); }
          else fail();
        }
      },
      destroy: function () {
        if (!alive) return;
        alive = false;
        clear();
      },
    };
  }

  window.InspectorRouteMap = { create: create };
})();
