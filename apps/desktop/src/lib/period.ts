/**
 * The only calendar arithmetic in TS (MASTER §5.4, X-17): months (`YYYY-MM`) and civil days
 * (`YYYY-MM-DD`), used only to build query inputs and links. Rust validates every period and
 * date it receives. Nothing here touches money or formats a percentage.
 */

const MONTH = /^(\d{4})-(0[1-9]|1[0-2])$/;
const DAY = /^(\d{4})-(0[1-9]|1[0-2])-(\d{2})$/;

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

export function isMonth(s: string): boolean {
  return MONTH.test(s);
}

export function isDay(s: string): boolean {
  const m = DAY.exec(s);
  if (!m) return false;
  const day = Number(m[3]);
  return day >= 1 && day <= daysIn(Number(m[1]), Number(m[2]));
}

export function isYear(s: string): boolean {
  return /^\d{4}$/.test(s);
}

/** `{year, month}` of a `YYYY-MM` (month 1–12). */
export function monthParts(ym: string): { year: number; month: number } {
  const [year, month] = ym.split("-").map(Number);
  return { year: year ?? 0, month: month ?? 0 };
}

function daysIn(year: number, month: number) {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

/** The month of a civil day. */
export function monthOf(day: string): string {
  return day.slice(0, 7);
}

/** The current month in local time. */
export function currentMonth(now: Date = new Date()): string {
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}`;
}

/** `ym` moved by `n` months (negative goes back). */
export function addMonths(ym: string, n: number): string {
  const { year, month } = monthParts(ym);
  const index = year * 12 + (month - 1) + n;
  return `${pad(Math.floor(index / 12), 4)}-${pad((index % 12) + 1)}`;
}

/** `ym` moved by `n` years, keeping the month number (year mode, MASTER §5.4). */
export function addYears(ym: string, n: number): string {
  return addMonths(ym, 12 * n);
}

/** The `size`-month window ending at `ym`, both ends inclusive. */
export function monthWindow(ym: string, size = 12): { from: string; to: string } {
  return { from: addMonths(ym, -(size - 1)), to: ym };
}

/** A month's first and last civil day. */
export function monthBounds(ym: string): { from: string; to: string } {
  const { year, month } = monthParts(ym);
  return { from: `${ym}-01`, to: `${ym}-${pad(daysIn(year, month))}` };
}

/** A year's first and last civil day. */
export function yearBounds(year: string): { from: string; to: string } {
  return { from: `${year}-01-01`, to: `${year}-12-31` };
}

/** Day `d` (1-based) of `ym` as a civil date. */
export function dayOf(ym: string, d: number): string {
  return `${ym}-${pad(d)}`;
}

/** Weekday of day `d` of `ym`: 0 = Sunday … 6 = Saturday. */
export function weekdayOf(ym: string, d: number): number {
  const { year, month } = monthParts(ym);
  return new Date(Date.UTC(year, month - 1, d)).getUTCDay();
}

/** Today's civil date in local time. */
export function today(now: Date = new Date()): string {
  return `${currentMonth(now)}-${pad(now.getDate())}`;
}
