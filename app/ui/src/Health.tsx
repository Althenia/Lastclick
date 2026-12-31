import { Show } from "solid-js";
import { useApp } from "./App";
import { Bars } from "./Charts";
import { dateStr, fromUnix, MON } from "./format";

function How() {
  return (
    <details class="how">
      <summary>How health is measured</summary>
      <p>
        SteelSeries mice report only a battery percentage and whether they are charging. There is no voltage, capacity or cycle count to read.
        SteelMouse times every discharge in hours the mouse is awake, scales partial discharges to a full charge, and compares your latest five
        charges with your first five.
      </p>
      <p>RGB lighting, polling rate and cable use all move the number, so treat it as a trend, not a lab measurement.</p>
    </details>
  );
}

export function Health() {
  const app = useApp();
  const H = () => app.view().health;
  return (
    <>
      <Show
        when={H().pct != null && H().baseline != null && H().recent != null}
        fallback={
          <div class="empty left">
            <h3>Not enough charges yet</h3>
            <p>Health compares how long full charges last. It needs {H().needed} complete discharges; {H().cycles.length} recorded so far.</p>
            <div class="meter" role="progressbar" aria-label="Discharges recorded" aria-valuemin="0" aria-valuemax={H().needed} aria-valuenow={H().cycles.length}>
              <i style={{ width: Math.min(100, (H().cycles.length / H().needed) * 100).toFixed(0) + "%" }} />
            </div>
          </div>
        }
      >
        <Measured />
      </Show>
      <How />
    </>
  );
}

function Measured() {
  const app = useApp();
  const H = () => app.view().health;
  const L = () => app.view().lifetime;
  const recent = () => H().recent!, base = () => H().baseline!;
  const trend = () => (recent() < base() - 0.5 ? "down from" : recent() > base() + 0.5 ? "up from" : "the same as");
  const t80 = () => {
    const t = H().t80;
    if (t) {
      const d = fromUnix(t);
      return MON[d.getMonth()] + " " + d.getFullYear();
    }
    return H().pct! <= 80 ? "Reached" : "Not in sight";
  };
  return (
    <>
      <div class="health-top"><span class="big num">{H().pct}%</span><span class="badge">Estimate</span></div>
      <p class="sub">
        A full charge now lasts about <b>{Math.round(recent())} h</b> of use, {trend()} <b>{Math.round(base())} h</b> when tracking began.
      </p>
      <div class="chart-wrap" style={{ "margin-top": "12px" }}>
        <Bars cycles={H().cycles} base={base()} />
      </div>
      <div class="legend">
        <span><i style={{ background: "var(--accent)" }} />Hours of use per charge</span>
        <span><i class="dash2" />Your first {Math.min(5, H().cycles.length)} charges</span>
      </div>
      <dl class="facts">
        <div><dt>Charges</dt><dd class="num">{L().charges}</dd></div>
        <div><dt>Tracked since</dt><dd>{L().since ? dateStr(fromUnix(L().since!)) : "–"}</dd></div>
        <div><dt>Total use</dt><dd class="num">{Math.round(L().useHours).toLocaleString("en-US")} h</dd></div>
        <div><dt>80% health around</dt><dd>{t80()}</dd></div>
      </dl>
    </>
  );
}
