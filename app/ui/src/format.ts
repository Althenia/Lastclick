/** Pure formatting and geometry helpers. `now` is unix seconds; dates are local. */
import type { FPoint } from "./api";

export const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
export const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

const pad = (n: number) => String(n).padStart(2, "0");
export const hm = (d: Date) => pad(d.getHours()) + ":" + pad(d.getMinutes());
export const sod = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
export const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
export const at = (now: number, hours: number) => new Date(now * 1000 + hours * 36e5);
/** Round a forecast offset to the nearest hour, as the notifications do. */
export const roundAt = (now: number, hours: number) => at(now, Math.round(hours));
export const fromUnix = (t: number) => new Date(t * 1000);

/** "today", "tomorrow", "yesterday", "Wed", or "Wed 6 Jan" a week or more away. */
export function dayName(d: Date, now: number): string {
  const n = Math.round((sod(d) - sod(fromUnix(now))) / 864e5);
  if (n === 0) return "today";
  if (n === 1) return "tomorrow";
  if (n === -1) return "yesterday";
  if (n >= 7 || n <= -7) return DAYS[d.getDay()] + " " + d.getDate() + " " + MON[d.getMonth()];
  return DAYS[d.getDay()];
}
export const when = (d: Date, now: number) => dayName(d, now) + " " + hm(d);

/** "45 min", "7 h", "2 d 3 h". */
export function dur(h: number): string {
  if (h <= 0) return "0 min";
  if (h < 1) return Math.max(1, Math.round(h * 60)) + " min";
  const t = Math.round(h);
  if (t < 36) return t + " h";
  const d = Math.floor(t / 24), r = t % 24;
  return r ? `${d} d ${r} h` : `${d} d`;
}

export const dateStr = (d: Date) => `${d.getDate()} ${MON[d.getMonth()]} ${d.getFullYear()}`;

/** "just now", "4 min ago", "3 h ago". */
export function ago(t: number, nowMs: number): string {
  const m = Math.round((nowMs / 1000 - t) / 60);
  if (m < 1) return "just now";
  if (m < 60) return m + " min ago";
  const h = Math.round(m / 60);
  return h < 36 ? h + " h ago" : dur(h) + " ago";
}

/** First fractional hour at which a discharging forecast reaches `thr`. */
export function crossT(p: FPoint[], thr: number): number | null {
  if (!p.length) return null;
  if (!p[0].ch && p[0].v <= thr) return 0;
  for (let i = 1; i < p.length; i++) {
    const a = p[i - 1], b = p[i];
    if (!b.ch && a.v > thr && b.v <= thr) return a.f + (a.v - thr) / (a.v - b.v);
  }
  return null;
}

/** Quick picks for the forecast: 23:00 on each of the next three nights. */
export function nextNights(now: number): { f: number; l: string }[] {
  const out = [];
  for (let f = 1; f <= 72; f++) {
    const t = at(now, f);
    if (t.getHours() === 23) out.push({ f, l: (dayName(t, now) === "today" ? "Tonight" : cap(dayName(t, now))) + " 23:00" });
  }
  return out;
}

/** X-axis labels for an hour range `x0..x1` around now. */
export function ticks(x0: number, x1: number, now: number): { x: number; l: string }[] {
  const span = x1 - x0, out = [];
  for (let h = Math.ceil(x0); h <= x1; h++) {
    const t = at(now, h), fr = (h - x0) / span;
    if (fr < 0.03 || fr > 0.92) continue;
    if (span <= 30) {
      if (t.getHours() % 6 === 0) out.push({ x: h, l: hm(t) });
    } else if (t.getHours() === 0) {
      const dd = Math.round((sod(t) - sod(fromUnix(now))) / 864e5);
      if (span <= 200) out.push({ x: h, l: DAYS[t.getDay()] });
      else if (((dd % 7) + 7) % 7 === 0) out.push({ x: h, l: t.getDate() + " " + MON[t.getMonth()] });
    }
  }
  return out;
}

/** Split a series at unknown points so a gap is drawn as a gap. */
export function runs<T extends { v: number | null }>(p: T[]): (T & { v: number })[][] {
  const out: (T & { v: number })[][] = [];
  let cur: (T & { v: number })[] = [];
  for (const q of p) {
    if (q.v == null) {
      if (cur.length) out.push(cur);
      cur = [];
    } else cur.push(q as T & { v: number });
  }
  if (cur.length) out.push(cur);
  return out;
}

/** Y domain for the health bars: round steps that fit every bar and the baseline. */
export function barDomain(hs: number[], base: number): { lo: number; hi: number } {
  const max = Math.max(...hs, base), min = Math.min(...hs, base);
  const step = max > 60 ? 20 : max > 24 ? 10 : 5;
  const lo = Math.max(0, Math.floor((min * 0.8) / step) * step);
  const hi = Math.max(lo + step, Math.ceil((max * 1.08) / step) * step);
  return { lo, hi };
}

/** ARIA state value; Solid drops an attribute bound to `false`, and these must read "false". */
export const ab = (b: boolean): "true" | "false" => (b ? "true" : "false");
