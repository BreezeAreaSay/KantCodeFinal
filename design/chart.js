// График «по дням»: один ряд акцентом, прошлый период — приглушённым пунктиром. Наведение показывает оба значения.
// В приложении это компонент; здесь — тот же рисунок на чистом SVG.
function dayChart(root, { days, now, before, labelNow, labelBefore }) {
  // рисуем в настоящих пикселях карточки, чтобы подписи осей не растягивались вместе с графиком
  const W = Math.max(480, Math.round(root.getBoundingClientRect().width)), H = 280, L = 30, R = 8, T = 8, B = 24;
  const max = Math.ceil(Math.max(...now, ...before) / 20) * 20;
  const k = 1;
  const x = (i) => L + (i * (W - L - R)) / (days.length - 1);
  const y = (v) => T + (H - T - B) * (1 - v / max);
  const path = (a) => a.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`).join(" ");
  const ticks = [0, max / 4, max / 2, (3 * max) / 4, max];
  const every = Math.ceil(days.length / Math.max(4, Math.floor(W / 130)));
  const ns = "http://www.w3.org/2000/svg";
  root.innerHTML = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Поступления по дням">
    <g class="chart__grid">${ticks.map((t) => `<line x1="${L}" x2="${W - R}" y1="${y(t)}" y2="${y(t)}"/>`).join("")}</g>
    <g class="chart__axis">${ticks.map((t) => `<text x="${L - 8}" y="${y(t) + 4}" text-anchor="end">${t}</text>`).join("")}
      ${days.map((d, i) => (i % every === 0 || i === days.length - 1 ? `<text x="${x(i)}" y="${H - 6}" text-anchor="${i === days.length - 1 ? "end" : i === 0 ? "start" : "middle"}">${d}</text>` : "")).join("")}</g>
    <path class="chart__area" d="${path(now)} L${x(days.length - 1)} ${y(0)} L${x(0)} ${y(0)} Z"/>
    <path class="chart__line chart__line--muted" d="${path(before)}"/>
    <path class="chart__line" d="${path(now)}"/>
    <line class="chart__cross" x1="0" x2="0" y1="${T}" y2="${H - B}" visibility="hidden"/>
    <circle class="chart__end" r="5" cx="${x(days.length - 1)}" cy="${y(now[now.length - 1])}"/>
    <rect x="${L}" y="${T}" width="${W - L - R}" height="${H - T - B}" fill="transparent"/>
  </svg><div class="tip"></div>`;
  const svg = root.querySelector("svg"), cross = root.querySelector(".chart__cross"), dot = root.querySelector(".chart__end"), tip = root.querySelector(".tip");
  const show = (i) => {
    cross.setAttribute("x1", x(i)); cross.setAttribute("x2", x(i)); cross.setAttribute("visibility", "visible");
    dot.setAttribute("cx", x(i)); dot.setAttribute("cy", y(now[i]));
    tip.textContent = "";
    const date = document.createElement("div"); date.className = "tip__date"; date.textContent = days[i]; tip.append(date);
    for (const [cls, value, label] of [["", now[i], labelNow], ["muted", before[i], labelBefore]]) {
      const row = document.createElement("div"); row.className = "tip__row";
      const key = document.createElement("i"); key.className = cls;
      const b = document.createElement("b"); b.textContent = value;
      const s = document.createElement("span"); s.textContent = label;
      row.append(key, b, s); tip.append(row);
    }
    tip.style.left = Math.min(x(i) * k + 12, svg.getBoundingClientRect().width - 170) + "px";
    tip.style.top = "8px"; tip.style.opacity = 1;
  };
  svg.addEventListener("pointermove", (e) => {
    const r = svg.getBoundingClientRect();
    const i = Math.round((((e.clientX - r.left) / r.width) * W - L) / ((W - L - R) / (days.length - 1)));
    show(Math.max(0, Math.min(days.length - 1, i)));
  });
  svg.addEventListener("pointerleave", () => {
    cross.setAttribute("visibility", "hidden"); tip.style.opacity = 0;
    dot.setAttribute("cx", x(days.length - 1)); dot.setAttribute("cy", y(now[now.length - 1]));
  });
  return { show };
}
