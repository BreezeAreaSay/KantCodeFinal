// Оболочка макетов: боковая панель и верхняя строка. В приложении это один компонент на все экраны.
(function () {
  const active = document.body.dataset.active;
  const crumbs = (document.body.dataset.crumbs || "").split(">").map((s) => s.trim());
  const nav = [
    ["my-day", "my-day.html", "list-checks", "Мой день"],
    ["appeals", "appeal.html", "inbox", "Обращения", 8],
    ["deadlines", "#", "calendar-clock", "Сроки"],
    ["visits", "#", "route", "Выезды"],
    ["houses", "#", "house", "Дома"],
    ["companies", "#", "building-2", "Управляющие компании"],
    ["load", "load.html", "users", "Нагрузка"],
  ];
  const icon = (name, cls = "icon--l") => `<svg class="icon ${cls}"><use href="#i-${name}"/></svg>`;
  document.getElementById("rail").innerHTML =
    `<a class="rail__logo" href="my-day.html" title="Помощник инспектора">${icon("shield-alert")}</a>` +
    nav.map(([id, href, ic, label, count]) =>
      `<a class="rail__item" href="${href}" title="${label}" aria-label="${label}"${id === active ? ' aria-current="page"' : ""}>${icon(ic)}${count ? `<span class="rail__count" title="Срочных у вас">${count}</span>` : ""}</a>`).join("") +
    `<span class="spacer"></span><button class="rail__me" title="Инспектор 1 — сменить специалиста">И1</button>`;
  document.getElementById("topbar").innerHTML =
    `<nav class="crumbs" aria-label="Где вы">${icon("panel-left", "")}<span>Помощник инспектора</span>` +
    crumbs.map((c, i) => `${icon("chevron-right", "icon--s")}${i === crumbs.length - 1 ? `<b>${c}</b>` : `<span>${c}</span>`}`).join("") + `</nav>` +
    `<span class="spacer"></span>` +
    `<button class="searchbtn">${icon("search", "")}<span>Адрес, номер обращения или УК</span><span class="kbd">Ctrl K</span></button>` +
    `<span class="today">вторник, 17 ноября</span>` +
    `<button class="iconbtn" id="theme" title="Светлая или тёмная тема">${icon("sun", "")}</button>`;
  document.getElementById("theme").onclick = () => {
    const root = document.documentElement;
    root.dataset.theme = root.dataset.theme === "light" ? "dark" : "light";
  };
})();
