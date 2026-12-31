import { createMemo, For, Show } from "solid-js";
import type { Cycle, FPoint } from "./api";
import { barDomain, MON, runs, ticks } from "./format";

/** One hourly history point; `x` is hours relative to now (0 = now). */
export interface Pt { x: number; v: number | null; ch: boolean }

export const CW = 356;
const CH = 140, CPT = 12, CPB = 20;
const F = (n: number) => n.toFixed(1);
const Y = (v: number) => CPT + (1 - v / 100) * (CH - CPT - CPB);

/** Level over time: history, charging bands, the low alert, and optionally the forecast and a scrubber. */
export function Chart(props: {
  id: string;
  x0: number;
  x1: number;
  now: number;
  past: Pt[];
  future?: FPoint[];
  low: number;
  scrub?: number;
  label: string;
}) {
  const X = (x: number) => ((x - props.x0) / (props.x1 - props.x0)) * CW;
  const bands = createMemo(() => {
    const p = props.past, out: { x: number; w: number }[] = [];
    for (let i = 0; i < p.length; ) {
      if (!p[i].ch) { i++; continue; }
      let j = i;
      while (j + 1 < p.length && p[j + 1].ch) j++;
      const a = Math.max(0, X(p[i].x - 1));
      out.push({ x: a, w: Math.max(2, X(p[j].x) - a) });
      i = j + 1;
    }
    return out;
  });
  const segments = createMemo(() => runs(props.past));
  const pathOf = (r: { x: number; v: number }[]) => r.map((q, n) => (n ? "L" : "M") + F(X(q.x)) + "," + F(Y(q.v))).join("");
  const gaps = createMemo(() => {
    const s = segments(), out: { x1: number; y1: number; x2: number; y2: number }[] = [];
    for (let k = 1; k < s.length; k++) {
      const a = s[k - 1][s[k - 1].length - 1], b = s[k][0];
      out.push({ x1: X(a.x), y1: Y(a.v), x2: X(b.x), y2: Y(b.v) });
    }
    return out;
  });
  const future = createMemo(() => {
    const f = props.future;
    if (!f || f.length < 2) return null;
    const up = f.map((q, k) => (k ? "L" : "M") + F(X(q.f)) + "," + F(Y(q.hi))).join("");
    const dn = f.slice().reverse().map(q => "L" + F(X(q.f)) + "," + F(Y(q.lo))).join("");
    return { band: up + dn + "Z", line: f.map((q, k) => (k ? "L" : "M") + F(X(q.f)) + "," + F(Y(q.v))).join("") };
  });
  const knob = createMemo(() => {
    if (props.scrub == null) return null;
    const p = props.future?.[props.scrub];
    return { x: F(X(props.scrub)), y: F(Y(p ? p.v : 0)) };
  });
  const lowY = () => F(Y(props.low));

  return (
    <svg class="chart" viewBox={`0 0 ${CW} ${CH}`} role="img" aria-label={props.label}>
      <defs>
        <linearGradient id={`g-${props.id}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="var(--accent)" stop-opacity=".32" />
          <stop offset="1" stop-color="var(--accent)" stop-opacity="0" />
        </linearGradient>
      </defs>
      <For each={bands()}>{b => <rect class="c-chg" x={F(b.x)} y={CPT} width={F(b.w)} height={CH - CPT - CPB} />}</For>
      <For each={[0, 50, 100]}>{v => <line class="c-grid" x1="0" x2={CW} y1={Y(v)} y2={Y(v)} />}</For>
      <text class="c-tick" x={CW - 4} y={Y(100) + 11} text-anchor="end">100%</text>
      <text class="c-tick" x={CW - 4} y={Y(50) - 3} text-anchor="end">50%</text>
      <For each={ticks(props.x0, props.x1, props.now)}>
        {t => (
          <>
            <line class="c-grid" x1={F(X(t.x))} x2={F(X(t.x))} y1={CPT} y2={CH - CPB} />
            <text class="c-tick" x={F(X(t.x) + 3)} y={CH - 6}>{t.l}</text>
          </>
        )}
      </For>
      <line class="c-low" x1="0" x2={CW} y1={lowY()} y2={lowY()} />
      <text class="c-lowt" x="4" y={F(Y(props.low) - 4)}>{props.low}% alert</text>
      <For each={gaps()}>{g => <line class="c-gap" x1={F(g.x1)} y1={F(g.y1)} x2={F(g.x2)} y2={F(g.y2)} />}</For>
      <For each={segments()}>
        {r =>
          r.length < 2 ? (
            <circle cx={F(X(r[0].x))} cy={F(Y(r[0].v))} r="1.5" fill="var(--accent)" />
          ) : (
            <>
              <path d={`${pathOf(r)}L${F(X(r[r.length - 1].x))},${Y(0)}L${F(X(r[0].x))},${Y(0)}Z`} fill={`url(#g-${props.id})`} />
              <path class="c-line" d={pathOf(r)} />
            </>
          )
        }
      </For>
      <Show when={future()}>
        {f => (
          <>
            <path class="c-band" d={f().band} />
            <path class="c-fut" d={f().line} />
          </>
        )}
      </Show>
      <Show when={props.x1 > 0}>
        <line class="c-now" x1={F(X(0))} x2={F(X(0))} y1={CPT - 6} y2={CH - CPB} />
        <text class="c-tick strong" x={F(X(0) - 4)} y={CPT - 1} text-anchor="end">Now</text>
      </Show>
      <Show when={knob()}>
        {k => (
          <g>
            <line class="c-scrub" x1={k().x} x2={k().x} y1={CPT - 6} y2={CH - CPB} />
            <circle class="c-knob" r="5" cx={k().x} cy={k().y} />
          </g>
        )}
      </Show>
    </svg>
  );
}

/** Hours of use per full charge, one bar per measured discharge, with the first-charges baseline. */
export function Bars(props: { cycles: Cycle[]; base: number }) {
  const Hh = 132, pt = 10, pb = 20;
  const dom = createMemo(() => barDomain(props.cycles.map(c => c.h), props.base));
  const Yb = (v: number) => pt + (1 - (v - dom().lo) / (dom().hi - dom().lo)) * (Hh - pt - pb);
  const bw = () => CW / props.cycles.length;
  const grid = () => [dom().lo, (dom().lo + dom().hi) / 2, dom().hi];
  const first = () => new Date(props.cycles[0].t * 1000);
  const label = () => {
    const c = props.cycles;
    return `Hours of use per charge across ${c.length} charges, from ${Math.round(c[0].h)} h to ${Math.round(c[c.length - 1].h)} h`;
  };
  return (
    <svg class="chart" viewBox={`0 0 ${CW} ${Hh}`} role="img" aria-label={label()}>
      <For each={grid()}>{v => <line class="c-grid" x1="0" x2={CW} y1={Yb(v)} y2={Yb(v)} />}</For>
      <For each={props.cycles}>
        {(c, i) => (
          <rect
            class={["c-bar", { recent: i() >= props.cycles.length - 5 }]}
            x={(i() * bw() + 1).toFixed(1)}
            y={Yb(c.h).toFixed(1)}
            width={Math.max(1, bw() - 2).toFixed(1)}
            height={Math.max(0, Yb(dom().lo) - Yb(c.h)).toFixed(1)}
            rx="1.5"
          />
        )}
      </For>
      <line class="c-base" x1="0" x2={CW} y1={Yb(props.base).toFixed(1)} y2={Yb(props.base).toFixed(1)} />
      <For each={grid()}>{v => <text class="c-tick" x="4" y={v === dom().hi ? Yb(v) + 11 : Yb(v) - 3}>{Math.round(v)} h</text>}</For>
      <text class="c-tick" x="2" y={Hh - 6}>{MON[first().getMonth()]} {first().getFullYear()}</text>
      <text class="c-tick" x={CW - 2} y={Hh - 6} text-anchor="end">Latest</text>
    </svg>
  );
}
