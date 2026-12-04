// Сохраняет положение исходного экрана при переходе по ссылке с back.
(function () {
  "use strict";
  var prefix = "inspector:return:";
  function localUrl(url) { return url.pathname + url.search + url.hash; }
  function storage() { try { return window.sessionStorage; } catch (_) { return null; } }
  function save(key) {
    var s = storage();
    if (!s) return;
    var detail = document.querySelector(".detail");
    try { s.setItem(prefix + key, JSON.stringify({ y: window.scrollY, detail: detail ? detail.scrollTop : null })); } catch (_) {}
  }
  function restore(key) {
    var s = storage(), position;
    try { position = s && JSON.parse(s.getItem(prefix + key)); } catch (_) { return; }
    if (!position) return;
    var started = Date.now();
    var timer = window.setInterval(function () {
      var current = localUrl(new URL(window.location.href));
      if (current !== key) { if (Date.now() - started > 10000) window.clearInterval(timer); return; }
      var detail = document.querySelector(".detail");
      var loading = document.querySelector('[role="status"]');
      var enough = document.documentElement.scrollHeight >= position.y + window.innerHeight - 2;
      var detailReady = position.detail == null || (detail && detail.scrollHeight >= position.detail + detail.clientHeight - 2);
      if ((!loading && enough && detailReady) || Date.now() - started > 10000) {
        window.clearInterval(timer);
        window.scrollTo(0, position.y);
        if (detail && position.detail != null) detail.scrollTop = position.detail;
        try { s.removeItem(prefix + key); } catch (_) {}
      }
    }, 100);
  }
  document.addEventListener("click", function (event) {
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    var target = event.target instanceof Element && event.target.closest("a[href]");
    if (!target || target.target || target.origin !== window.location.origin) return;
    var url = new URL(target.href);
    if (target.classList.contains("topbar__back") || target.classList.contains("work__back")) {
      restore(localUrl(url));
      return;
    }
    var back = url.searchParams.get("back");
    if (!back) return;
    try {
      var source = new URL(window.atob(back), window.location.origin);
      if (source.origin === window.location.origin) save(localUrl(source));
    } catch (_) {}
  }, true);
})();
