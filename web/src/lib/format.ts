// Форматирование дат и чисел по-русски. Даты с сервера приходят строкой «ГГГГ-ММ-ДД».

const MONTHS = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_SHORT = ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];

export function parseDate(iso: string): Date {
  const [y, m, d] = iso.slice(0, 10).split("-").map(Number);
  return new Date(y, m - 1, d);
}

/** 17.11.2026 */
export function fmtDate(iso?: string | null): string {
  if (!iso) return "—";
  const [y, m, d] = iso.slice(0, 10).split("-");
  return `${d}.${m}.${y}`;
}

/** 17 ноября */
export function fmtDayMonth(iso?: string | null): string {
  if (!iso) return "—";
  const dt = parseDate(iso);
  return `${dt.getDate()} ${MONTHS[dt.getMonth()]}`;
}

/** «2026-03» -> «мар 2026» */
export function fmtMonth(ym: string): string {
  const [y, m] = ym.split("-");
  return `${MONTHS_SHORT[Number(m) - 1]} ${y}`;
}

export function fmtNumber(n: number | null | undefined): string {
  return n == null ? "—" : n.toLocaleString("ru-RU");
}

export function fmtMoney(n: number | null | undefined): string {
  return n == null ? "—" : `${Math.round(n).toLocaleString("ru-RU")} ₽`;
}

/** plural(3, "день", "дня", "дней") -> «дня» */
export function plural(n: number, one: string, few: string, many: string): string {
  const a = Math.abs(n) % 100;
  const b = a % 10;
  if (a > 10 && a < 20) return many;
  if (b === 1) return one;
  if (b > 1 && b < 5) return few;
  return many;
}

/** «осталось 2 дня», «истекает сегодня», «вышел 3 дня назад» */
export function fmtDaysLeft(days: number): string {
  if (days < 0) return `срок вышел ${-days} ${plural(-days, "день", "дня", "дней")} назад`;
  if (days === 0) return "срок истекает сегодня";
  return `осталось ${days} ${plural(days, "день", "дня", "дней")}`;
}
