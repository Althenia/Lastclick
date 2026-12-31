import { createMemo, createSignal, For, Show } from "solid-js";
import { useApp } from "./App";
import { Chart } from "./Charts";
import { ab, cap, clamp, crossT, dayName, dur, fromUnix, hm, nextNights, roundAt, sod, at, when } from "./format";
import { Bolt, Mark } from "./icons";

const RING_C = 2 * Math.PI * 44;

export function levelColor(v: number, charging: boolean, low: number, critical: number): string {
  if (charging) return "var(--charge)";
  return v <= critical ? "var(--crit)" : v <= low ? "var(--warn)" : "var(--good)";
}

export function NoMouse() {
  const app = useApp();
  return (
    <div class="empty">
      <div class="mark"><Mark size={64} /></div>
      <h3>No SteelSeries wireless mouse found</h3>
      <p>Plug in the 2.4 GHz receiver or connect the USB cable. SteelMouse picks the mouse up on its own.</p>
      <div class="row-btns center">
        <button class="btn primary" type="button" onClick={() => app.refresh()}>Check again</button>
        <button class="btn" type="button" onClick={() => app.analyze()}>Report an unsupported mouse…</button>
      </div>
      <Show when={app.analyzeNote()}>{n => <span class={n().err ? "note-err" : "note-ok"} role="status">{n().text}</span>}</Show>
    </div>
  );
}

export function Now() {
  const app = useApp();
  const v = () => app.view();
  return (
    <Show
      when={v().level != null && v().status !== "none"}
      fallback={
        v().status === "starting" ? (
          <div class="empty">
            <div class="mark"><Mark size={64} /></div>
            <h3>Looking for your mouse…</h3>
            <p>SteelMouse is reading the receiver.</p>
          </div>
        ) : (
          <NoMouse />
        )
      }
    >
      <Reading />
    </Show>
  );
}

function Reading() {
  const app = useApp();
  const v = () => app.view();
  const s = () => v().settings;
  const level = () => v().level ?? 0;
  const asleep = () => v().status !== "reading";
  const fc = () => app.fc();
  const hasFc = () => fc().length > 1;
  const empty = createMemo(() => (hasFc() ? crossT(fc(), 0) : null));
  const lowAt = createMemo(() => (hasFc() ? crossT(fc(), s().low) : null));

  const hero = createMemo(() => {
    const V = v(), lv = level(), low = s().low, e = empty(), lt = lowAt();
    const W = (h: number) => when(roundAt(V.now, h), V.now);
    const chargeRate = V.rates?.charge ?? null;
    if (V.charging) {
      return {
        title: chargeRate && lv < 100 ? "Charging · full in " + dur((100 - lv) / chargeRate) : lv >= 100 ? "Fully charged" : "Charging",
        sub: e != null ? "Then lasts until ~" + W(e) + " at your usual pace." : chargeRate ? "" : "SteelMouse is timing this charge.",
        pill: ["var(--charge)", V.connection === "cable" ? "Charging over USB" : "Charging"],
      };
    }
    if (asleep()) {
      const read = V.readAt ? fromUnix(V.readAt) : null;
      const where = read ? " " + (sod(read) === sod(fromUnix(V.now)) ? "at " + hm(read) : when(read, V.now)) : "";
      return {
        title: V.status === "starting" ? "Checking your mouse…" : "Mouse is asleep",
        sub: `Last reading ${lv}%${where}. Move the mouse to wake it, then refresh.`,
        pill: ["var(--text-3)", hasFc() ? "Forecast uses the last reading" : "Waiting for a reading"],
      };
    }
    if (V.learning) {
      return {
        title: "Learning your usage",
        sub: "The forecast appears after about a day of normal use. " + dur(V.learning.hours) + " logged so far.",
        pill: ["var(--text-3)", "Collecting readings"],
      };
    }
    if (lv <= low) {
      return {
        title: "Charge soon",
        sub: e != null ? `Empty in about ${dur(e)}, around ${W(e)}.` : "Plug in when you can.",
        pill: [lv <= s().critical ? "var(--crit)" : "var(--warn)", `Below your ${low}% alert`],
      };
    }
    const r = V.rates;
    const rate = !r ? "" : r.active > 0 ? r.active.toFixed(1) + "% per hour of use" : (r.wall * 24).toFixed(0) + "% per day";
    return {
      title: e != null ? "Lasts until ~" + W(e) : "Lasts more than 14 days",
      sub: (e != null ? dur(e) + " at your usual pace" : "At your usual pace") + (lt != null ? ` · ${low}% alert ~${W(lt)}` : ""),
      pill: ["var(--good)", rate],
    };
  });

  const ringColor = () => (asleep() ? "var(--text-3)" : levelColor(level(), v().charging, s().low, s().critical));
  const lastCharge = () => {
    const V = v();
    if (V.charging) return "Now";
    if (!V.lastCharge) return "Not yet";
    const lc = fromUnix(V.lastCharge);
    return Math.abs(sod(lc) - sod(fromUnix(V.now))) <= 864e5 ? cap(when(lc, V.now)) : cap(dayName(lc, V.now));
  };

  return (
    <>
      <div class="hero">
        <div class={["ring", { dim: asleep() }]} role="img" aria-label={`Battery ${level()}%${v().charging ? ", charging" : ""}`}>
          <svg viewBox="0 0 104 104" aria-hidden="true">
            <circle class="trk" cx="52" cy="52" r="44" />
            <circle
              class="arc"
              cx="52"
              cy="52"
              r="44"
              style={{ stroke: ringColor(), "stroke-dasharray": RING_C.toFixed(1), "stroke-dashoffset": (RING_C * (1 - level() / 100)).toFixed(1) }}
            />
          </svg>
          <div class="val num" aria-hidden="true">
            <span>
              {level()}<small>%</small>
              <Show when={v().charging}><span class="ringbolt"><Bolt /></span></Show>
            </span>
          </div>
        </div>
        <div>
          <h3>{hero().title}</h3>
          <p>{hero().sub}</p>
          <span class="pill"><span class="dot" style={{ background: hero().pill[0] }} />{hero().pill[1]}</span>
        </div>
      </div>
      <Show when={hasFc()} fallback={<SoFar />}>
        <Forecast />
      </Show>
      <dl class="stats">
        <div><dt>Used today</dt><dd class="num">{dur(v().usedTodayHours)}</dd></div>
        <div>
          <dt>Drain in use</dt>
          <dd class="num">
            <Show when={v().rates && v().rates!.active > 0} fallback="–">{v().rates!.active.toFixed(1)}%<small> /h</small></Show>
          </dd>
        </div>
        <div><dt>Last charge</dt><dd>{lastCharge()}</dd></div>
      </dl>
    </>
  );
}

function SoFar() {
  const app = useApp();
  const back = createMemo(() => {
    const h = app.hist(), known = h.findIndex(p => p.v != null);
    return known < 0 ? 8 : clamp(h.length - 1 - known, 8, 48);
  });
  return (
    <section class="sec">
      <div class="sec-h"><h4>So far</h4></div>
      <div class="chart-wrap">
        <Chart id="fr" x0={-back()} x1={0} now={app.view().now} past={app.hist().slice(-(back() + 1))} low={app.view().settings.low} label="Battery readings so far" />
      </div>
      <p class="readout">
        <Show when={app.view().learning}>Keep SteelMouse running; it reads quietly in the background and the forecast unlocks after about a day.</Show>
      </p>
    </section>
  );
}

function Forecast() {
  const app = useApp();
  const v = () => app.view();
  const low = () => v().settings.low;
  const [scrub, setScrub] = createSignal(9);
  const nights = createMemo(() => nextNights(v().now));

  const read = createMemo(() => {
    const f = scrub(), p = app.fc()[f], t = cap(when(at(v().now, f), v().now));
    if (!p || p.v <= 0) return { t, empty: true, v: 0, lo: 0, hi: 0, verdict: "Charge before then." };
    const L = low();
    const verdict = p.ch
      ? "Still charging."
      : p.lo > L
        ? `Lasts, with room above your ${L}% alert.`
        : p.v > L
          ? `Close to your ${L}% alert. A top-up first is safer.`
          : `Below your ${L}% alert by then. Charge before.`;
    return { t, empty: false, v: Math.round(p.v), lo: Math.round(p.lo), hi: Math.round(p.hi), verdict };
  });
  const valueText = () => {
    const r = read();
    return (r.empty ? `${r.t}: likely empty` : `${r.t}: about ${r.v}% (likely ${r.lo}–${r.hi}%)`) + ". " + r.verdict;
  };

  let svgHost!: HTMLDivElement;
  const fromPointer = (e: PointerEvent) => {
    const r = svgHost.querySelector("svg")!.getBoundingClientRect();
    setScrub(clamp(Math.round(-48 + ((e.clientX - r.left) / r.width) * 120), 0, 72));
  };
  const onKey = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 6 : 1;
    let f = scrub();
    if (e.key === "ArrowRight" || e.key === "ArrowUp") f += step;
    else if (e.key === "ArrowLeft" || e.key === "ArrowDown") f -= step;
    else if (e.key === "PageUp") f += 12;
    else if (e.key === "PageDown") f -= 12;
    else if (e.key === "Home") f = 0;
    else if (e.key === "End") f = 72;
    else return;
    e.preventDefault();
    setScrub(clamp(f, 0, 72));
  };
  return (
    <section class="sec" aria-labelledby="fc-h">
      <div class="sec-h"><h4 id="fc-h">Will it last?</h4><span class="hint">Drag the chart or use arrow keys</span></div>
      <div class="chips">
        <For each={nights()}>
          {n => <button class="chip" type="button" aria-pressed={ab(scrub() === n.f)} onClick={() => setScrub(n.f)}>{n.l}</button>}
        </For>
      </div>
      <div
        class="chart-wrap"
        id="fcw"
        ref={svgHost}
        tabindex="0"
        role="slider"
        aria-label="Forecast time, hours from now"
        aria-valuemin="0"
        aria-valuemax="72"
        aria-valuenow={scrub()}
        aria-valuetext={valueText()}
        onKeyDown={onKey}
        onPointerDown={e => {
          svgHost.setPointerCapture(e.pointerId);
          fromPointer(e);
        }}
        onPointerMove={e => svgHost.hasPointerCapture(e.pointerId) && fromPointer(e)}
      >
        <Chart
          id="fc"
          x0={-48}
          x1={72}
          now={v().now}
          past={app.hist().slice(-49)}
          future={app.fc().filter(p => p.f <= 72)}
          low={low()}
          scrub={scrub()}
          label="Battery over the past 2 days and forecast for the next 3"
        />
      </div>
      <p class="readout" id="readout">
        <Show
          when={!read().empty}
          fallback={<><b>{read().t}</b>: likely empty</>}
        >
          <b>{read().t}</b>: about <b class="num">{read().v}%</b>{" "}
          <span class="muted num">(likely {read().lo}–{read().hi}%)</span>
        </Show>
        <span class="verdict">{read().verdict}</span>
      </p>
    </section>
  );
}
