import { createMemo, createSignal, For } from "solid-js";
import { useApp } from "./App";
import { Chart } from "./Charts";
import { ab, cap, dur, fromUnix, when } from "./format";
import { Bolt } from "./icons";

const RANGES = [["24h", "24 hours", 24], ["7d", "7 days", 168], ["30d", "30 days", 720]] as const;
type Range = (typeof RANGES)[number][0];

export function History() {
  const app = useApp();
  const v = () => app.view();
  const [range, setRange] = createSignal<Range>("7d");
  const hours = () => RANGES.find(r => r[0] === range())![2];
  const charges = createMemo(() => {
    const from = v().now - hours() * 3600;
    return v().charges.filter(c => c.end >= from).slice().reverse().slice(0, 5);
  });
  return (
    <>
      <div class="seg" role="group" aria-label="Range">
        <For each={RANGES}>
          {r => <button type="button" aria-pressed={ab(range() === r[0])} onClick={() => setRange(r[0])}>{r[1]}</button>}
        </For>
      </div>
      <div class="chart-wrap" style={{ "margin-top": "12px" }}>
        <Chart id="hi" x0={-hours()} x1={0} now={v().now} past={app.hist().slice(-(hours() + 1))} low={v().settings.low} label={`Battery history for the last ${hours()} hours`} />
      </div>
      <div class="legend">
        <span><i style={{ background: "var(--accent)" }} />Battery</span>
        <span><i style={{ background: "var(--charge)", opacity: ".5" }} />Charging</span>
        <span><i class="dash" />{v().settings.low}% alert</span>
      </div>
      <section class="sec">
        <div class="sec-h">
          <h4>Charges</h4>
          <span class="hint">{charges().length ? `${charges().length} in this range` : "None in this range"}</span>
        </div>
        <ul class="events">
          <For each={charges()}>
            {c => (
              <li>
                <span class="ic"><Bolt /></span>
                <span>
                  <span class="t num">{c.from}% → {c.to}%</span>
                  <span class="s">{cap(when(fromUnix(c.start), v().now))}</span>
                </span>
                <span class="d num">{c.ongoing ? "Charging" : dur((c.end - c.start) / 3600)}</span>
              </li>
            )}
          </For>
        </ul>
      </section>
    </>
  );
}
