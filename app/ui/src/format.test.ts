import { describe, expect, test } from "bun:test";
import { ago, barDomain, crossT, dayName, dur, nextNights, runs, ticks, when } from "./format";

// Thu 31 Dec 2026 14:00 local; tests run with TZ=Asia/Bangkok (see package.json).
const NOW = new Date(2026, 11, 31, 14, 0).getTime() / 1000;

describe("format", () => {
  test("durations match the app's wording", () => {
    expect([0, 0.004, 0.5, 7.4, 35.4, 48, 51].map(dur)).toEqual(["0 min", "1 min", "30 min", "7 h", "35 h", "2 d", "2 d 3 h"]);
  });

  test("day names switch to a date a week or more away", () => {
    const d = (h: number) => new Date(NOW * 1000 + h * 36e5);
    expect(when(d(0), NOW)).toBe("today 14:00");
    expect(when(d(10), NOW)).toBe("tomorrow 00:00");
    expect(dayName(d(-24), NOW)).toBe("yesterday");
    expect(dayName(d(6 * 24), NOW)).toBe("Wed");
    expect(dayName(d(7 * 24), NOW)).toBe("Thu 7 Jan");
  });

  test("ago", () => {
    expect(ago(NOW, NOW * 1000 + 20e3)).toBe("just now");
    expect(ago(NOW, NOW * 1000 + 4 * 60e3)).toBe("4 min ago");
    expect(ago(NOW, NOW * 1000 + 3 * 36e5)).toBe("3 h ago");
  });

  test("crossing interpolates and ignores charging", () => {
    const p = [0, 1, 2, 3].map(f => ({ f, v: 30 - 10 * f, lo: 0, hi: 0, ch: false }));
    expect(crossT(p, 15)).toBeCloseTo(1.5);
    expect(crossT(p, 40)).toBe(0);
    expect(crossT(p, -5)).toBeNull();
    expect(crossT([{ f: 0, v: 5, lo: 5, hi: 5, ch: true }, { f: 1, v: 40, lo: 40, hi: 40, ch: false }], 10)).toBeNull();
  });

  test("three nights at 23:00", () => {
    expect(nextNights(NOW).map(n => n.l)).toEqual(["Tonight 23:00", "Tomorrow 23:00", "Sat 23:00"]);
    expect(nextNights(NOW)[0].f).toBe(9);
  });

  test("ticks: hours for a day, weekdays for a week", () => {
    expect(ticks(-24, 0, NOW).map(t => t.l)).toEqual(["18:00", "00:00", "06:00", "12:00"]);
    expect(ticks(-168, 0, NOW).map(t => t.l)).toEqual(["Fri", "Sat", "Sun", "Mon", "Tue", "Wed", "Thu"]);
  });

  test("runs split at gaps", () => {
    const r = runs([{ v: 1 }, { v: null }, { v: 2 }, { v: 3 }, { v: null }]);
    expect(r.map(x => x.length)).toEqual([1, 2]);
  });

  test("bar domain fits short and long batteries", () => {
    expect(barDomain([16, 15, 14], 16)).toEqual({ lo: 10, hi: 20 });
    expect(barDomain([88, 80, 72], 88)).toEqual({ lo: 40, hi: 100 });
  });
});
