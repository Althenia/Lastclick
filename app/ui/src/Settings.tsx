import { createEffect, createMemo, createSignal, For, type ParentProps, Show } from "solid-js";
import { api, type Settings, type TrayStyle } from "./api";
import { type Note, useApp } from "./App";
import { ab, crossT, roundAt, when } from "./format";

type BoolKey = { [K in keyof Settings]: Settings[K] extends boolean ? K : never }[keyof Settings];

function Switch(props: { id: string; label: string; help?: string; on: boolean; onToggle: (on: boolean) => void }) {
  return (
    <div class="set">
      <span class="lbl">
        <span class="t" id={`l-${props.id}`}>{props.label}</span>
        <Show when={props.help}><span class="help" id={`h-${props.id}`}>{props.help}</span></Show>
      </span>
      <button
        class="switch"
        type="button"
        role="switch"
        aria-checked={ab(props.on)}
        aria-labelledby={`l-${props.id}`}
        aria-describedby={props.help ? `h-${props.id}` : undefined}
        onClick={() => props.onToggle(!props.on)}
      />
    </div>
  );
}

function Seg<T extends string | number>(props: { labelledby: string; options: readonly (readonly [T, string])[]; value: T; onPick: (v: T) => void }) {
  return (
    <div class="seg" role="group" aria-labelledby={props.labelledby}>
      <For each={props.options}>
        {o => <button type="button" aria-pressed={ab(props.value === o[0])} onClick={() => props.onPick(o[0])}>{o[1]}</button>}
      </For>
    </div>
  );
}

function Select(props: { id: string; labelledby: string; options: readonly (readonly [number, string])[]; value: number; disabled?: boolean; onPick: (v: number) => void }) {
  return (
    <span class="sel">
      <select id={props.id} aria-labelledby={props.labelledby} disabled={props.disabled} onChange={e => props.onPick(+e.currentTarget.value)}>
        <For each={props.options}>{o => <option value={o[0]} selected={o[0] === props.value}>{o[1]}</option>}</For>
      </select>
    </span>
  );
}

function Group(props: ParentProps<{ id: string; title: string }>) {
  return (
    <section class="set-g" aria-labelledby={props.id}>
      <h4 id={props.id}>{props.title}</h4>
      {props.children}
    </section>
  );
}

function Status(props: { note: Note | null }) {
  return <Show when={props.note}>{n => <span class={n().err ? "note-err" : "note-ok"} role="status">{n().text}</span>}</Show>;
}

export function SettingsPanel() {
  const app = useApp();
  const v = () => app.view();
  const s = () => v().settings;
  const toggle = (k: BoolKey) => (on: boolean) => app.save({ [k]: on });

  // Alert thresholds: a draft while dragging, committed on release. Critical always stays below low.
  const [draft, setDraft] = createSignal<{ low: number; critical: number; clamped: boolean } | null>(null);
  const low = () => draft()?.low ?? s().low;
  const crit = () => draft()?.critical ?? s().critical;
  const onRange = (which: "low" | "critical") => (e: InputEvent & { currentTarget: HTMLInputElement }) => {
    const value = +e.currentTarget.value;
    const l = which === "low" ? value : low();
    let c = which === "critical" ? value : crit();
    const clamped = c >= l;
    if (clamped) c = l - 5;
    // A rejected drag must move the thumb back; an equal signal write alone would not.
    if (which === "critical" && clamped) e.currentTarget.value = String(c);
    setDraft({ low: l, critical: c, clamped });
  };
  const commit = async () => {
    const d = draft();
    if (!d) return;
    await app.save({ low: d.low, critical: d.critical });
    setDraft(null);
  };

  const lowHelp = createMemo(() => {
    const V = v(), fc = app.fc(), L = low();
    if (V.status === "none" || fc.length < 2) return "You get one alert when the battery crosses this level.";
    if (!V.charging && (V.level ?? 100) <= L) return "Already below this level now.";
    const t = crossT(fc, L);
    return t != null ? "At your usual pace: around " + when(roundAt(V.now, t), V.now) + "." : "Not within the next 14 days.";
  });
  const critHelp = () => (draft()?.clamped ? "Critical stays below the low alert." : "Repeats every 30 min until you plug in.");

  // The preview is the app's own tray renderer, so it cannot drift from the real icon.
  const [preview, setPreview] = createSignal<string[]>([]);
  createEffect(
    () => [s().trayStyle, s().colorByLevel, s().low, s().critical, v().level, v().charging, v().status, v().light] as const,
    ([style]) => {
      let live = true;
      api.trayPreview(style).then(u => live && setPreview(u));
      return () => {
        live = false;
      };
    },
  );
  const dpr = () => window.devicePixelRatio || 1;

  const [startNote, setStartNote] = createSignal<Note | null>(null);
  const [dataNote, setDataNote] = createSignal<Note | null>(null);
  const [confirmReset, setConfirmReset] = createSignal(false);
  const auto = () => v().autostart;
  const startHelp = () =>
    auto().blocked
      ? "Turned off in Windows Settings › Apps › Startup. Turn SteelMouse on there."
      : auto().enabled
        ? "Adds SteelMouse to your startup apps. No administrator rights needed."
        : "SteelMouse runs only when you open it.";
  const setAuto = async (on: boolean) => {
    try {
      app.apply(await api.setAutostart(on));
      setStartNote(null);
    } catch (e) {
      setStartNote({ text: String(e), err: true });
    }
  };
  const exportCsv = async () => {
    try {
      const r = await api.exportHistory();
      setDataNote({ text: `Saved ${r.rows.toLocaleString("en-US")} readings to ${r.path.split(/[\\/]/).pop()} in Downloads.` });
    } catch (e) {
      setDataNote({ text: String(e), err: true });
    }
  };
  const days = () => {
    const since = v().lifetime.since;
    return since ? Math.max(1, Math.round((v().now - since) / 86400)) : 0;
  };
  const reset = async () => {
    try {
      app.apply(await api.resetHistory());
      setConfirmReset(false);
      setDataNote({ text: "History deleted. SteelMouse starts learning again." });
    } catch (e) {
      setDataNote({ text: String(e), err: true });
    }
  };
  let cancelBtn: HTMLButtonElement | undefined, resetBtn: HTMLButtonElement | undefined;
  createEffect(
    () => confirmReset(),
    open => queueMicrotask(() => (open ? cancelBtn : resetBtn)?.focus()),
    { defer: true },
  );


  return (
    <>
      <Group id="sg-n" title="Notifications">
        <div class="set col">
          <label class="t" for="r-low">Low battery alert</label>
          <div class="range">
            <input type="range" id="r-low" min="10" max="50" step="5" value={low()} aria-describedby="h-low" onInput={onRange("low")} onChange={commit} />
            <output id="o-low" class="num" for="r-low">{low()}%</output>
          </div>
          <span class="help" id="h-low">{lowHelp()}</span>
        </div>
        <div class="set col">
          <label class="t" for="r-crit">Critical alert</label>
          <div class="range">
            <input type="range" id="r-crit" min="5" max="25" step="5" value={crit()} aria-describedby="h-crit" onInput={onRange("critical")} onChange={commit} />
            <output id="o-crit" class="num" for="r-crit">{crit()}%</output>
          </div>
          <span class="help" id="h-crit">{critHelp()}</span>
        </div>
        <Switch id="eveningReminder" label="Evening forecast reminder" help="Warns you the evening before if tomorrow’s usual use would drop below your low alert." on={s().eveningReminder} onToggle={toggle("eveningReminder")} />
        <div class="set indent">
          <span class="lbl"><span class="t" id="l-reminderHour">Remind at</span></span>
          <Select id="s-reminderHour" labelledby="l-reminderHour" options={[[19, "19:00"], [20, "20:00"], [21, "21:00"], [22, "22:00"]]} value={s().reminderHour} disabled={!s().eveningReminder} onPick={h => app.save({ reminderHour: h })} />
        </div>
        <Switch id="notifyFull" label="Fully charged" help="Tells you when it is safe to unplug." on={s().notifyFull} onToggle={toggle("notifyFull")} />
        <Switch id="holdFullscreen" label="Hold during full-screen games" help="Delivered when you leave the game. Windows Do not disturb is always respected." on={s().holdFullscreen} onToggle={toggle("holdFullscreen")} />
        <Switch id="sound" label="Play a sound" on={s().sound} onToggle={toggle("sound")} />
        <div class="set"><button class="btn" type="button" onClick={() => api.testNotification()}>Send a test notification</button></div>
      </Group>

      <Group id="sg-t" title="Tray icon">
        <div class="set col">
          <span class="t" id="l-tray">Style</span>
          <Seg<TrayStyle> labelledby="l-tray" options={[["mouse", "Mouse"], ["number", "Number"], ["ring", "Ring"]]} value={s().trayStyle} onPick={t => app.save({ trayStyle: t })} />
          <div class="preview" id="preview" aria-hidden="true">
            <For each={preview()}>
              {(u, i) => <span><img src={u} width={[16, 20, 24, 32][i()] / dpr()} height={[16, 20, 24, 32][i()] / dpr()} alt="" /></span>}
            </For>
            <small>100 · 125 · 150 · 200% scaling</small>
          </div>
        </div>
        <Switch id="colorByLevel" label="Color by level" help="Green, amber below your low alert, red at critical." on={s().colorByLevel} onToggle={toggle("colorByLevel")} />
      </Group>

      <Group id="sg-r" title="Readings and forecast">
        <div class="set">
          <span class="lbl"><span class="t" id="l-poll">Check the battery every</span><span class="help">Forecasts stay hourly at any interval.</span></span>
          <Select id="s-poll" labelledby="l-poll" options={[[1, "1 min"], [5, "5 min"], [10, "10 min"], [30, "30 min"], [60, "1 hour"]]} value={s().pollMinutes} onPick={m => app.save({ pollMinutes: m })} />
        </div>
        <div class="set col">
          <span class="t" id="l-lb">Learn from the last</span>
          <Seg<number> labelledby="l-lb" options={[[7, "7 days"], [14, "14 days"], [30, "30 days"]]} value={s().lookbackDays} onPick={d => app.save({ lookbackDays: d })} />
        </div>
        <Switch id="followRhythm" label="Follow my daily rhythm" help="Forecasts by the hours you usually use the mouse, not a straight line." on={s().followRhythm} onToggle={toggle("followRhythm")} />
      </Group>

      <Group id="sg-s" title="Startup">
        <Switch id="autostart" label="Start with Windows" help={startHelp()} on={auto().enabled && !auto().blocked} onToggle={setAuto} />
        <Show when={auto().blocked}>
          <div class="set"><button class="btn" type="button" onClick={() => api.openStartupSettings()}>Open Startup apps</button></div>
        </Show>
        <Status note={startNote()} />
        <Switch id="startInTray" label="Start in the tray" help="No window at sign-in, just the icon." on={s().startInTray} onToggle={toggle("startInTray")} />
      </Group>

      <section class="set-g" aria-labelledby="sg-d">
        <h4 id="sg-d">Data</h4>
        <span class="help">History stays on this PC. Nothing is uploaded.</span>
        <div class="set">
          <button class="btn" type="button" onClick={exportCsv}>Export history (CSV)</button>
          <span class="row-btns">
            <Show
              when={confirmReset()}
              fallback={<button class="btn danger" type="button" ref={el => (resetBtn = el)} onClick={() => setConfirmReset(true)}>Reset history…</button>}
            >
              <button class="btn danger" type="button" onClick={reset}>Delete {days() === 1 ? "1 day" : `${days()} days`} of history</button>
              <button class="btn" type="button" ref={el => (cancelBtn = el)} onClick={() => setConfirmReset(false)}>Cancel</button>
            </Show>
          </span>
        </div>
        <Status note={dataNote()} />
        <div class="set"><button class="btn" type="button" onClick={() => app.analyze()}>Analyze or report a mouse…</button></div>
        <Status note={app.analyzeNote()} />
        <span class="help">SteelMouse {v().version} · based on steel-mouse by Emre Yurtseven (MIT)</span>
      </section>
    </>
  );
}
