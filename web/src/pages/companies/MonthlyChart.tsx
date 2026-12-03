// График «обращения по месяцам»: один ряд столбцов на обычном SVG. Общий для карточек компании и дома.
import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import type { MonthCount } from "../../api/types";
import { fmtDate, fmtMonth, fmtNumber, parseDate, plural } from "../../lib/format";
import { Card, Empty, Section } from "../../ui";
import "./MonthlyChart.css";

// Размеры рисунка в пикселях.
const PLOT_HEIGHT = 168;
const TOP = 30; // место под подсказку над самым высоким столбцом
const BOTTOM = 38; // две строки подписей: месяц и год
const RIGHT = 8;
const HEIGHT = TOP + PLOT_HEIGHT + BOTTOM;
const BAR_MAX = 24;
const BAR_RADIUS = 4;
const BAND_MAX = 96; // когда месяцев мало, столбцы не разъезжаются на всю ширину
const LABEL_MIN_PITCH = 44; // ближе подписи месяцев слипаются
const AXIS_MIN_TOP = 4; // одно-два обращения не должны выглядеть столбом во всю высоту
const TIP_EDGE = 80; // ближе к краю подсказка прижимается к столбцу, а не центрируется

/** Все месяцы подряд от первого до последнего; месяцы без обращений — нули. */
function fillMonths(data: MonthCount[], until?: string | null): MonthCount[] {
  if (!data.length) return [];
  const known = new Map(data.map((d) => [d.month, d.n]));
  const keys = [...known.keys()].sort();
  const untilMonth = until ? until.slice(0, 7) : "";
  const last = untilMonth > keys[keys.length - 1] ? untilMonth : keys[keys.length - 1];
  let [y, m] = keys[0].split("-").map(Number);
  const out: MonthCount[] = [];
  for (let i = 0; i < 600; i++) {
    const key = `${y}-${String(m).padStart(2, "0")}`;
    out.push({ month: key, n: known.get(key) ?? 0 });
    if (key >= last) break;
    m += 1;
    if (m > 12) { m = 1; y += 1; }
  }
  return out;
}

/** Шаг оси: 1, 2, 5, 10, 20… — так, чтобы линий сетки было не больше четырёх. */
function axisStep(max: number): number {
  if (max <= 4) return 1;
  const raw = max / 4;
  const pow = 10 ** Math.floor(Math.log10(raw));
  return ([1, 2, 5, 10].find((k) => k * pow >= raw) ?? 10) * pow;
}

/** Через сколько месяцев ставить подпись: каждый (если их мало), квартал, полгода или год. */
function labelStep(count: number, band: number): number {
  if (count <= 6) return 1;
  if (3 * band >= LABEL_MIN_PITCH) return 3;
  if (6 * band >= LABEL_MIN_PITCH) return 6;
  return 12;
}

/** Столбец: сверху скруглён, у основания прямой. */
function barPath(x: number, w: number, top: number, base: number): string {
  const r = Math.min(BAR_RADIUS, w / 2, base - top);
  return `M${x},${base}V${top + r}A${r},${r} 0 0 1 ${x + r},${top}H${x + w - r}A${r},${r} 0 0 1 ${x + w},${top + r}V${base}Z`;
}

function isMonthEnd(iso: string): boolean {
  const d = parseDate(iso);
  return new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate() === d.getDate();
}

const appealsWord = (n: number) => plural(n, "обращение", "обращения", "обращений");

interface Props {
  /** Заголовок: из него должно быть понятно, что изображено. */
  title: string;
  data: MonthCount[];
  /** «Сегодня» прототипа (ГГГГ-ММ-ДД): ряд дотягивается до текущего месяца, даже если обращений в нём не было. */
  until?: string | null;
  /** Что написать, когда показывать нечего. */
  emptyText?: string;
}

export function MonthlyChart({ title, data, until, emptyText = "За последние два года обращений не было." }: Props) {
  const months = useMemo(() => fillMonths(data, until), [data, until]);
  return (
    <Section title={title}>
      <Card>
        {months.length ? <Chart title={title} months={months} until={until} /> : <Empty>{emptyText}</Empty>}
      </Card>
    </Section>
  );
}

function Chart({ title, months, until }: { title: string; months: MonthCount[]; until?: string | null }) {
  const plotRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [active, setActive] = useState<number | null>(null);
  const [byKeyboard, setByKeyboard] = useState(false);
  const [tableOpen, setTableOpen] = useState(false);

  // Ширина берётся от контейнера и пересчитывается, когда он меняется.
  useLayoutEffect(() => {
    const el = plotRef.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const observer = new ResizeObserver(([entry]) => setWidth(Math.round(entry.contentRect.width)));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const count = months.length;
  const max = Math.max(...months.map((m) => m.n));
  const step = axisStep(max);
  const axisTop = Math.max(AXIS_MIN_TOP, Math.ceil(max / step) * step);
  const ticks: number[] = [];
  for (let t = 0; t <= axisTop; t += step) ticks.push(t);

  const left = Math.max(28, fmtNumber(axisTop).length * 7 + 14);
  const plotWidth = Math.max(0, Math.min(width - left - RIGHT, count * BAND_MAX));
  const band = plotWidth / count;
  const barWidth = Math.max(1, Math.min(BAR_MAX, band - 2));
  const base = TOP + PLOT_HEIGHT;
  const yOf = (n: number) => base - (n / axisTop) * PLOT_HEIGHT;
  const centerOf = (i: number) => left + band * (i + 0.5);

  // Подписи месяцев: не на каждом столбце; год — у января и у первой подписи.
  const everyN = labelStep(count, band);
  let labelled = months.map((m, i) => ({ i, name: fmtMonth(m.month).split(" ")[0], year: m.month.slice(0, 4), monthNo: Number(m.month.slice(5, 7)) }))
    .filter((l) => (l.monthNo - 1) % everyN === 0);
  if (!labelled.length) labelled = [{ i: 0, name: fmtMonth(months[0].month).split(" ")[0], year: months[0].month.slice(0, 4), monthNo: 0 }];

  const current = active != null && active < count ? active : null;
  const shown = current != null ? months[current] : null;
  const shownText = shown ? `${fmtNumber(shown.n)} ${appealsWord(shown.n)}` : "";
  const tipX = current == null ? 0 : centerOf(current);
  const tipAlign = tipX < TIP_EDGE ? "start" : tipX > width - TIP_EDGE ? "end" : "center";
  const tipLeft = current == null ? 0 : tipAlign === "start" ? left + band * current : tipAlign === "end" ? left + band * (current + 1) : tipX;

  const lastMonth = months[count - 1].month;
  const lastIsPartial = !!until && until.length >= 10 && until.slice(0, 7) === lastMonth && !isMonthEnd(until);

  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (!band) return;
    const i = Math.floor((e.clientX - e.currentTarget.getBoundingClientRect().left - left) / band);
    setActive(i >= 0 && i < count ? i : null);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    let next: number | null;
    if (e.key === "ArrowLeft") next = current == null ? count - 1 : Math.max(0, current - 1);
    else if (e.key === "ArrowRight") next = current == null ? 0 : Math.min(count - 1, current + 1);
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = count - 1;
    else if (e.key === "Escape") next = null;
    else return;
    e.preventDefault();
    setByKeyboard(true);
    setActive(next);
  };

  return (
    <figure className="companies__chart" aria-label={title}>
      <div
        ref={plotRef}
        className="companies__chart-plot"
        style={{ height: HEIGHT }}
        tabIndex={0}
        role="group"
        aria-label={`Столбцы с ${fmtMonth(months[0].month)} по ${fmtMonth(lastMonth)}. Стрелки влево и вправо показывают число за месяц; те же числа есть в таблице под графиком.`}
        onPointerMove={onPointerMove}
        onPointerDown={onPointerMove}
        onPointerLeave={() => setActive(null)}
        onFocus={(e) => {
          // При переходе с клавиатуры сразу показываем последний месяц; щелчок мышью подсказку не двигает.
          if (!e.currentTarget.matches(":focus-visible")) return;
          setByKeyboard(true);
          setActive((a) => a ?? count - 1);
        }}
        onBlur={() => { setActive(null); setByKeyboard(false); }}
        onKeyDown={onKeyDown}
      >
        {width > 0 ? (
          <svg width={width} height={HEIGHT} aria-hidden="true">
            {current != null ? <rect className="companies__chart-band" x={left + band * current} y={TOP} width={band} height={PLOT_HEIGHT} /> : null}
            {ticks.map((t) => (
              <g key={t}>
                {t > 0 ? <line className="companies__chart-grid" x1={left} x2={left + plotWidth} y1={yOf(t)} y2={yOf(t)} /> : null}
                <text className="companies__chart-tick" x={left - 8} y={yOf(t)} dy="0.32em" textAnchor="end">{fmtNumber(t)}</text>
              </g>
            ))}
            {months.map((m, i) => m.n > 0 ? (
              <path
                key={m.month}
                className={`companies__chart-bar${i === current ? " is-active" : ""}`}
                d={barPath(centerOf(i) - barWidth / 2, barWidth, Math.min(yOf(m.n), base - 2), base)}
              />
            ) : null)}
            <line className="companies__chart-base" x1={left} x2={left + plotWidth} y1={base} y2={base} />
            {labelled.map((l, k) => (
              <g key={l.i}>
                <text className="companies__chart-tick" x={centerOf(l.i)} y={base + 16} textAnchor="middle">{l.name}</text>
                {k === 0 || l.monthNo === 1 ? <text className="companies__chart-tick" x={centerOf(l.i)} y={base + 31} textAnchor="middle">{l.year}</text> : null}
              </g>
            ))}
          </svg>
        ) : null}
        {shown && width > 0 ? (
          <div className="companies__chart-tip" data-align={tipAlign} style={{ left: tipLeft, top: yOf(shown.n) - 6 }}>
            <strong>{shownText}</strong>
            <span>{fmtMonth(shown.month)}</span>
          </div>
        ) : null}
      </div>
      <span className="companies__chart-spoken" aria-live="polite">{shown && byKeyboard ? `${fmtMonth(shown.month)}: ${shownText}` : ""}</span>
      {lastIsPartial ? <p className="companies__chart-note">Последний столбец — неполный месяц: данные по {fmtDate(until)}.</p> : null}
      <details className="companies__chart-details" onToggle={(e) => setTableOpen(e.currentTarget.open)}>
        <summary>{tableOpen ? "Скрыть таблицу" : "Показать таблицей"}</summary>
        <table className="table companies__chart-table">
          <thead>
            <tr><th>Месяц</th><th className="num">Обращений</th></tr>
          </thead>
          <tbody>
            {months.map((m) => (
              <tr key={m.month}><td>{fmtMonth(m.month)}</td><td className="num">{fmtNumber(m.n)}</td></tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  );
}
