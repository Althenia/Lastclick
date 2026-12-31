import { type Accessor, createContext, createEffect, createMemo, createSignal, For, Match, onSettled, Show, Switch, useContext } from "solid-js";
import { api, type FPoint, type Settings, type View } from "./api";
import type { Pt } from "./Charts";
import { ab, ago, fromUnix, hm } from "./format";
import { Health } from "./Health";
import { History } from "./History";
import { Mark, MarkDefs, RefreshIcon } from "./icons";
import { Now } from "./Now";
import { SettingsPanel } from "./Settings";

export type Tab = "now" | "history" | "health" | "settings";
export interface Note { text: string; err?: boolean }

interface Ctx {
  view: Accessor<View>;
  hist: Accessor<Pt[]>;
  fc: Accessor<FPoint[]>;
  apply: (v: View) => void;
  save: (patch: Partial<Settings>) => Promise<void>;
  refresh: () => void;
  analyze: () => void;
  analyzeNote: Accessor<Note | null>;
}

export const AppCtx = createContext<Ctx>();
export const useApp = () => useContext(AppCtx);

const TABS: [Tab, string][] = [["now", "Now"], ["history", "History"], ["health", "Health"], ["settings", "Settings"]];
const CONN = { wireless: "2.4 GHz", cable: "USB cable", bluetooth: "Bluetooth" } as const;

declare global {
  interface Window { __LASTCLICK_TAB?: string }
}

export function App() {
  const [view, setView] = createSignal<View | null>(null);
  const [tab, setTab] = createSignal<Tab>((window.__LASTCLICK_TAB as Tab) || "now");

  onSettled(() => {
    const off: (() => void)[] = [];
    let alive = true;
    api.snapshot().then(v => alive && setView(v));
    api.onSnapshot(v => setView(v)).then(u => (alive ? off.push(u) : u()));
    api.onTab(t => setTab(t as Tab)).then(u => (alive ? off.push(u) : u()));
    const key = (e: KeyboardEvent) => e.key === "Escape" && api.hide();
    const menu = (e: MouseEvent) => !(e.target as Element).closest("input") && e.preventDefault();
    document.addEventListener("keydown", key);
    document.addEventListener("contextmenu", menu);
    return () => {
      alive = false;
      off.forEach(f => f());
      document.removeEventListener("keydown", key);
      document.removeEventListener("contextmenu", menu);
    };
  });

  return (
    <>
      <MarkDefs />
      <Show when={view()}>{v => <Shell view={v} setView={setView} tab={tab()} setTab={setTab} />}</Show>
    </>
  );
}

function Shell(props: { view: Accessor<View>; setView: (v: View) => void; tab: Tab; setTab: (t: Tab) => void }) {
  const view = () => props.view();
  const [meta, setMeta] = createSignal<Note | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [analyzeNote, setAnalyzeNote] = createSignal<Note | null>(null);
  const [clock, setClock] = createSignal(Date.now());
  const [ready, setReady] = createSignal(false);

  const hist = createMemo<Pt[]>(() => {
    const h = view().hours, n = h.length;
    return h.map((b, k) => ({ x: k - (n - 1), v: b.v, ch: b.ch }));
  });
  const fc = createMemo(() => view().forecast ?? []);

  const tabs = createMemo(() => (view().status === "none" && !view().records ? TABS.filter(t => t[0] === "now" || t[0] === "settings") : TABS));
  const current = createMemo<Tab>(() => (tabs().some(t => t[0] === props.tab) ? props.tab : "now"));

  const name = () => (view().status === "none" || !view().mouse ? "Lastclick" : view().mouse!);
  const metaText = () => {
    const m = meta();
    if (m) return m.text;
    const v = view(), conn = CONN[v.connection ?? "wireless"];
    if (v.status === "none") return "Looking for a receiver or cable";
    if (v.status === "starting") return "Checking…";
    if (v.status === "asleep") return conn + " · asleep" + (v.readAt ? " since " + hm(fromUnix(v.readAt)) : "");
    return conn + " · updated " + ago(v.readAt ?? v.now, clock());
  };

  const refresh = async () => {
    if (busy()) return;
    setBusy(true);
    setMeta({ text: "Checking…" });
    let next: Note | null = null;
    try {
      const v = await api.refresh();
      props.setView(v);
      if (v.status === "asleep") next = { text: "Couldn’t reach the mouse. Move it to wake it, then refresh.", err: true };
      else if (v.status === "none") next = { text: "Still no mouse found · checked just now", err: true };
    } catch (e) {
      next = { text: "Refresh failed: " + String(e), err: true };
    }
    setBusy(false);
    setMeta(next);
    if (next) setTimeout(() => setMeta(m => (m === next ? null : m)), 6000);
  };

  const analyze = async () => {
    setAnalyzeNote({ text: "Scanning SteelSeries devices…" });
    try {
      const path = await api.analyze();
      setAnalyzeNote({ text: `Saved ${path.split(/[\\/]/).pop()}. Attach it to an issue at github.com/yurtemre7/steel-mouse to add your mouse.` });
    } catch (e) {
      setAnalyzeNote({ text: String(e), err: true });
    }
  };

  const ctx: Ctx = {
    view: props.view,
    hist,
    fc,
    apply: props.setView,
    save: async patch => props.setView(await api.saveSettings({ ...view().settings, ...patch })),
    refresh,
    analyze,
    analyzeNote,
  };

  // Follow the taskbar theme, like the tray icon.
  createEffect(
    () => view().light,
    light => {
      document.documentElement.dataset.theme = light ? "light" : "dark";
    },
  );

  // The window grows with its content and is anchored above the tray by the app.
  let shell!: HTMLElement, inner!: HTMLDivElement;
  let last = 0;
  const fit = () => {
    const part = (s: string) => (shell.querySelector(s) as HTMLElement | null)?.offsetHeight ?? 0;
    // Header + tabs + content + the panel's 16 px padding top and bottom + the pause footer.
    const want = Math.max(520, Math.ceil(part(".fh") + part(".tabs") + inner.offsetHeight + 32 + part(".ff")));
    setReady(true);
    if (Math.abs(want - last) > 1) {
      last = want;
      api.fit(want);
    }
  };
  onSettled(() => {
    const ro = new ResizeObserver(() => fit());
    ro.observe(inner);
    const t = setInterval(() => setClock(Date.now()), 30_000);
    fit();
    return () => {
      ro.disconnect();
      clearInterval(t);
    };
  });

  createEffect(
    () => !!view().pausedUntil,
    () => queueMicrotask(fit),
    { defer: true },
  );

  const select = (t: Tab) => {
    props.setTab(t);
    queueMicrotask(() => document.getElementById("tab-" + t)?.focus({ preventScroll: true }));
  };
  const onTabKey = (e: KeyboardEvent) => {
    const list = tabs().map(t => t[0]), i = list.indexOf(current());
    const n = e.key === "ArrowRight" ? (i + 1) % list.length : e.key === "ArrowLeft" ? (i - 1 + list.length) % list.length : e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : -1;
    if (n < 0) return;
    e.preventDefault();
    select(list[n]);
  };
  const resume = async () => props.setView(await api.resumeNotifications());

  return (
    <AppCtx value={ctx}>
      <main class={["flyout", { ready: ready() }]} ref={shell} aria-labelledby="dev-name">
        <header class="fh">
          <div class="mark"><Mark size={36} /></div>
          <div class="id">
            <div class="name" id="dev-name">{name()}</div>
            <div class={["meta", { err: !!meta()?.err }]} id="meta" aria-live="polite">{metaText()}</div>
          </div>
          <button class="icon-btn" id="refresh" type="button" aria-label="Refresh now" aria-busy={busy() ? "true" : undefined} onClick={refresh}>
            <RefreshIcon />
          </button>
        </header>
        <div class="tabs" role="tablist" id="tabs" aria-label="Lastclick" onKeyDown={onTabKey}>
          <For each={tabs()}>
            {t => (
              <button
                class="tab"
                type="button"
                role="tab"
                id={`tab-${t[0]}`}
                aria-controls="panel"
                aria-selected={ab(current() === t[0])}
                tabindex={current() === t[0] ? 0 : -1}
                onClick={() => select(t[0])}
              >
                {t[1]}
              </button>
            )}
          </For>
        </div>
        <div class="fb" id="panel" role="tabpanel" aria-labelledby={`tab-${current()}`}>
          <div ref={inner}>
            <Switch>
              <Match when={current() === "now"}><Now /></Match>
              <Match when={current() === "history"}><History /></Match>
              <Match when={current() === "health"}><Health /></Match>
              <Match when={current() === "settings"}><SettingsPanel /></Match>
            </Switch>
          </div>
        </div>
        <Show when={view().pausedUntil}>
          {p => (
            <div class="ff" id="foot">
              <span>Notifications paused until {hm(fromUnix(p()))}</span>
              <button class="link" type="button" onClick={resume}>Resume</button>
            </div>
          )}
        </Show>
      </main>
    </AppCtx>
  );
}
