// Карта на экране «Мой день»: обращения специалиста точками по тяжести, дела из плана — номерами,
// горячие дома — кольцами. Всё нажимается: точка и кольцо открывают карточку с действием. Leaflet и OpenStreetMap,
// без ключей. Управляет ею crates/web-home/src/map.rs.
//
//   const map = InspectorHomeMap.create(element, { onFail });
//   map.draw({ points: [...], signals: [...], group_note });   // поля — в map.rs, структуры Dot, Ring и Scene
//   map.highlight(2);                              // номер дела из плана или null
//   map.filter({ crit: true, ser: true, calm: true, sig: true });
//   map.showAll(true);                             // показать и то, что за городом
//   map.destroy();
//
// Строки плана на странице помечены data-n: наведение на точку подсвечивает строку, нажатие — прокручивает к ней.
(function () {
  "use strict";

  var LEAFLET_JS = "/vendor/leaflet/leaflet.js";
  var LEAFLET_CSS = "/vendor/leaflet/leaflet.css";
  var TILES = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
  var ATTRIBUTION = '© участники <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener noreferrer">OpenStreetMap</a>';
  /** Центр Калининграда и «город» в градусах: точки дальше не растягивают карту, пока не нажали «Показать всё». */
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

  function sevKey(s) {
    return s >= 3 ? "crit" : s === 2 ? "ser" : "calm";
  }

  /** Строки плана с этими номерами: подсветить или снять подсветку. */
  function rows(ns, on) {
    ns.forEach(function (n) {
      var row = document.querySelector('.todo[data-n="' + n + '"]');
      if (row) row.classList.toggle("is-hl", on);
    });
  }

  function pointId(p) {
    var match = (p.href || "").match(/^\/appeals\/(\d+)/);
    return match ? match[1] : "";
  }

  /** Карточка одного обращения во всплывающем окне. */
  function itemHtml(p) {
    var head = '<div class="mpop__title">' + (p.n != null ? '<span class="mpop__n">' + (p.done ? "✓" : p.n) + "</span>" : "") + esc(p.title) + "</div>";
    var due = (p.due || "").split("\u001f");
    var meta = '<div class="mpop__meta">' + esc(p.address) + (due[0] ? ' · <span class="' + esc(p.due_class) + '" title="' + esc(due[1] || "") + '">' + esc(due[0]) + "</span>" : "") + "</div>" +
      (p.who ? '<div class="mpop__meta">' + esc(p.who) + "</div>" : "");
    var act;
    if (p.n != null && !p.done && p.action) {
      act = '<div class="mpop__step">Дело ' + p.n + " из плана: " + esc(p.step) + '</div><a class="btn btn--primary btn--s" href="' + esc(p.href) + '">Открыть обращение →</a>';
    } else {
      act = '<a class="mpop__link" href="' + esc(p.href) + '">Открыть обращение →</a>';
    }
    return '<div class="mpop__item">' + head + meta + act + "</div>";
  }

  function create(element, options) {
    var alive = true;
    var map = null;
    var layer = null;
    var scene = null;
    var hl = null;
    var resize = null;
    var all = false;
    var show = { crit: true, ser: true, calm: true, sig: true };
    var onFail = options && options.onFail;
    var params = new URLSearchParams(window.location.search);
    var selectedPoint = params.get("map_point");
    var selectedHouse = params.get("map_house");
    var restored = false;
    var activeMap = null;
    function saveMapState(event) {
      var link = event.target instanceof Element && event.target.closest("a[href]");
      if (!link || link.origin !== window.location.origin) return;
      try {
        var target = new URL(link.href);
        var encoded = target.searchParams.get("back");
        if (!encoded) return;
        var back = new URL(window.atob(encoded), window.location.origin);
        if (back.origin !== window.location.origin || back.pathname !== "/") return;
        window.sessionStorage.setItem("inspector:home:filter", JSON.stringify(show));
        window.sessionStorage.setItem("inspector:home:all", String(all));
        if (!back.searchParams.has("map_point") && !back.searchParams.has("map_house")) {
          back.searchParams.set(activeMap ? activeMap.key : "map_point", activeMap ? activeMap.id : "0");
          target.searchParams.set("back", window.btoa(back.pathname + back.search + back.hash));
          link.href = target.href;
        }
      } catch (_) {}
    }
    window.addEventListener("click", saveMapState, true);

    function visible(p) {
      return show[sevKey(p.severity)];
    }

    function render() {
      if (!map || !scene) return;
      var L = window.L;
      if (layer) layer.remove();
      layer = L.layerGroup().addTo(map);

      if (show.sig) {
        (scene.signals || []).forEach(function (s) {
          var label = s.show ? '<span class="sigpin__label">' + esc(s.label) + "</span>" : "";
          var m = L.marker([s.lat, s.lon], { title: s.label, keyboard: false, icon: L.divIcon({ className: "", html: '<div class="sigpin">' + label + "</div>", iconSize: [0, 0] }) }).addTo(layer);
          m.bindPopup('<div class="mpop"><div class="mpop__item"><div class="mpop__title">' + esc(s.title) + '</div><div class="mpop__meta">' + esc(s.text) +
            '</div><a class="mpop__link" href="' + esc(s.href) + '">Открыть дом →</a></div></div>', { className: "mpop-wrap", maxWidth: 300, autoPanPaddingTopLeft: [16, 110], autoPanPaddingBottomRight: [16, 16] });
          m.on("popupopen", function () { activeMap = { key: "map_house", id: String(s.id) }; });
          m.on("popupclose", function () { activeMap = null; });
          if (!restored && selectedHouse === String(s.id)) { m.openPopup(); restored = true; }
        });
      }

      // обращения одного дома — одна метка: у них одни координаты
      var groups = [];
      var byKey = {};
      (scene.points || []).filter(visible).forEach(function (p) {
        var key = p.lat.toFixed(5) + "," + p.lon.toFixed(5);
        if (!byKey[key]) { byKey[key] = { lat: p.lat, lon: p.lon, items: [] }; groups.push(byKey[key]); }
        byKey[key].items.push(p);
      });

      groups.forEach(function (g) {
        var numbered = g.items.filter(function (p) { return p.n != null; }).sort(function (a, b) { return a.n - b.n; });
        var ns = numbered.map(function (p) { return p.n; });
        var top = Math.max.apply(null, g.items.map(function (p) { return p.severity; }));
        var count = g.items.length > 1 ? '<span class="pincount">' + g.items.length + "</span>" : "";
        var html, z;
        if (numbered.length) {
          var first = numbered.filter(function (p) { return !p.done; })[0] || numbered[0];
          var allDone = numbered.every(function (p) { return p.done; });
          var cls = "numpin" + (allDone ? " numpin--done" : top >= 3 ? "" : " numpin--calm") + (ns.indexOf(hl) >= 0 ? " is-hl" : "");
          html = '<div class="' + cls + '" data-ns=" ' + ns.join(" ") + ' ">' + (allDone ? "✓" : first.n) + count + "</div>";
          z = 1000;
        } else {
          html = '<div class="dotpin dotpin--' + top + (g.items.length > 1 ? " dotpin--many" : "") + '">' + count + "</div>";
          z = 0;
        }
        var m = L.marker([g.lat, g.lon], { keyboard: false, zIndexOffset: z, riseOnHover: true, icon: L.divIcon({ className: "", html: html, iconSize: [0, 0] }) }).addTo(layer);
        var body = g.items.map(itemHtml).join("");
        var n = g.items.length;
        var word = n % 10 === 1 && n % 100 !== 11 ? "обращение" : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? "обращения" : "обращений";
        var tail = scene.group_note == null ? " — можно ответить одним запросом в УК" : scene.group_note;
        var note = n > 1 ? '<div class="mpop__note">' + n + " " + word + " по этому дому" + esc(tail) + "</div>" : "";
        m.bindPopup('<div class="mpop">' + note + body + "</div>", { className: "mpop-wrap", maxWidth: 320, minWidth: 240, maxHeight: 320, autoPanPaddingTopLeft: [16, 110], autoPanPaddingBottomRight: [16, 16] });
        m.on("popupopen", function () { activeMap = { key: "map_point", id: pointId(g.items[0]) }; });
        m.on("popupclose", function () { activeMap = null; });
        if (!restored && g.items.some(function (p) { return selectedPoint === pointId(p); })) { m.openPopup(); restored = true; }
        m.on("mouseover", function () { rows(ns, true); });
        m.on("mouseout", function () { rows(ns, false); });

      });
    }

    function fit() {
      var pts = (scene && scene.points || []);
      var shown = all ? pts : pts.filter(inCity);
      if (shown.length > 1) {
        map.fitBounds(window.L.latLngBounds(shown.map(function (p) { return [p.lat, p.lon]; })), { padding: [70, 50], maxZoom: 14 });
      } else if (shown.length === 1) {
        map.setView([shown[0].lat, shown[0].lon], 14);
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
          el.classList.toggle("is-hl", hl != null && (el.dataset.ns || "").indexOf(" " + hl + " ") >= 0);
        });
      },
      filter: function (next) {
        show = next;
        render();
      },
      showAll: function (on) {
        all = Boolean(on);
        if (map && scene) fit();
      },
      destroy: function () {
        alive = false;
        window.removeEventListener("click", saveMapState, true);
        if (resize) resize.disconnect();
        if (map) map.remove();
        map = null;
      },
    };
  }

  window.InspectorHomeMap = { create: create };
})();
