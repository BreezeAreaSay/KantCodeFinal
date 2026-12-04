// Карта на экране «Мой день»: обращения специалиста точками по тяжести, дела из плана — номерами,
// горячие дома — кольцами. Leaflet и OpenStreetMap, без ключей. Управляет ею crates/web-home/src/map.rs.
//
//   const map = InspectorHomeMap.create(element);
//   map.draw({ points: [{ lat, lon, severity, n, done }], signals: [{ lat, lon, label, show }] });
//   map.highlight(2);   // номер дела из плана или null
//   map.destroy();
(function () {
  "use strict";

  var LEAFLET_JS = "/vendor/leaflet/leaflet.js";
  var LEAFLET_CSS = "/vendor/leaflet/leaflet.css";
  var TILES = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
  var ATTRIBUTION = '© участники <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">OpenStreetMap</a>';
  /** Центр Калининграда и радиус «города» в градусах: точки дальше не растягивают карту, а считаются отдельно. */
  var CENTER = [54.715, 20.49];
  var CITY = 0.12;

  var loading = null;

  function load() {
    if (window.L) return Promise.resolve(window.L);
    if (!loading) {
      loading = new Promise(function (resolve, reject) {
        if (!document.querySelector('link[href="' + LEAFLET_CSS + '"]')) {
          var link = document.createElement("link");
          link.rel = "stylesheet";
          link.href = LEAFLET_CSS;
          document.head.appendChild(link);
        }
        var script = document.createElement("script");
        script.src = LEAFLET_JS;
        script.onload = function () { window.L ? resolve(window.L) : reject(new Error("Leaflet не загрузился")); };
        script.onerror = function () { script.remove(); reject(new Error("Leaflet не загрузился")); };
        document.head.appendChild(script);
      });
      loading.catch(function () { loading = null; });
    }
    return loading;
  }

  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; });
  }

  function inCity(p) {
    return Math.abs(p.lat - CENTER[0]) < CITY && Math.abs(p.lon - CENTER[1]) < CITY * 1.8;
  }

  function create(element, options) {
    var alive = true;
    var map = null;
    var layer = null;
    var scene = null;
    var hl = null;
    var resize = null;
    var onFail = options && options.onFail;

    function render() {
      if (!map || !scene) return;
      var L = window.L;
      if (layer) layer.remove();
      layer = L.layerGroup().addTo(map);
      (scene.signals || []).forEach(function (s) {
        var label = s.show ? '<span class="sigpin__label">' + esc(s.label) + "</span>" : "";
        L.marker([s.lat, s.lon], { title: s.label, keyboard: false, icon: L.divIcon({ className: "", html: '<div class="sigpin">' + label + "</div>", iconSize: [0, 0] }) }).addTo(layer);
      });
      var points = scene.points || [];
      points.filter(function (p) { return p.n == null; }).forEach(function (p) {
        L.marker([p.lat, p.lon], { keyboard: false, interactive: false, icon: L.divIcon({ className: "", html: '<div class="dotpin dotpin--' + p.severity + '"></div>', iconSize: [0, 0] }) }).addTo(layer);
      });
      // у обращений одного дома одни координаты: номера раздвигаем, чтобы верхний не закрывал нижний
      var seen = {};
      points.filter(function (p) { return p.n != null; }).forEach(function (p) {
        var key = p.lat.toFixed(5) + "," + p.lon.toFixed(5);
        var k = seen[key] = (seen[key] || 0) + 1;
        var lon = p.lon + (k - 1) * 0.0022;
        var cls = "numpin" + (p.done ? " numpin--done" : p.severity >= 3 ? "" : " numpin--calm") + (p.n === hl ? " is-hl" : "");
        L.marker([p.lat, lon], { keyboard: false, interactive: false, zIndexOffset: 1000 + (p.n === hl ? 500 : 0),
          icon: L.divIcon({ className: "", html: '<div class="' + cls + '" data-n="' + p.n + '">' + (p.done ? "✓" : p.n) + "</div>", iconSize: [0, 0] }) }).addTo(layer);
      });
    }

    function fit() {
      var city = (scene && scene.points || []).filter(inCity);
      if (city.length > 1) {
        map.fitBounds(window.L.latLngBounds(city.map(function (p) { return [p.lat, p.lon]; })), { padding: [70, 50], maxZoom: 14 });
      } else {
        map.setView(CENTER, 12);
      }
    }

    load().then(function (L) {
      if (!alive) return;
      map = L.map(element, { zoomControl: false });
      L.control.zoom({ position: "bottomright" }).addTo(map);
      map.attributionControl.setPrefix('<a href="https://leafletjs.com" target="_blank" rel="noopener noreferrer">Leaflet</a>');
      L.tileLayer(TILES, { maxZoom: 19, attribution: ATTRIBUTION }).addTo(map);
      map.setView(CENTER, 12);
      // карточка растёт вместе с планом слева: карте надо узнать свой новый размер
      if (window.ResizeObserver) {
        resize = new ResizeObserver(function () { if (map) map.invalidateSize(); });
        resize.observe(element);
      }
      if (scene) { fit(); render(); }
    }, function () {
      if (alive && typeof onFail === "function") onFail();
    });

    return {
      draw: function (next) {
        var first = !scene;
        scene = next;
        if (!map) return;
        if (first) fit();
        render();
      },
      highlight: function (n) {
        hl = n == null ? null : n;
        if (!map) return;
        element.querySelectorAll(".numpin").forEach(function (el) {
          el.classList.toggle("is-hl", String(hl) === el.dataset.n);
        });
      },
      destroy: function () {
        alive = false;
        if (resize) resize.disconnect();
        if (map) map.remove();
        map = null;
      },
    };
  }

  /** Сколько точек за пределами города: их карта не показывает, подпись над картой называет число. */
  function outside(points) {
    return (points || []).filter(function (p) { return !inCity(p); }).length;
  }

  window.InspectorHomeMap = { create: create, outside: outside };
})();
