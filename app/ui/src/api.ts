import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Mirrors `steelmouse_core::snapshot::Snapshot` plus the shell's `View` fields. Times are unix seconds. */
export type Status = "starting" | "reading" | "asleep" | "none";
export type TrayStyle = "mouse" | "number" | "ring";

export interface HourBin { t: number; v: number | null; ch: boolean; use: number }
export interface FPoint { f: number; v: number; lo: number; hi: number; ch: boolean }
export interface Rates { active: number; wall: number; charge: number | null }
export interface Charge { start: number; end: number; from: number; to: number; ongoing: boolean }
export interface Cycle { t: number; h: number }
export interface Health {
  needed: number;
  cycles: Cycle[];
  baseline: number | null;
  recent: number | null;
  pct: number | null;
  t80: number | null;
}
export interface Settings {
  low: number;
  critical: number;
  eveningReminder: boolean;
  reminderHour: number;
  notifyFull: boolean;
  holdFullscreen: boolean;
  sound: boolean;
  trayStyle: TrayStyle;
  colorByLevel: boolean;
  pollMinutes: number;
  lookbackDays: number;
  followRhythm: boolean;
  startInTray: boolean;
}
export interface View {
  now: number;
  status: Status;
  mouse: string | null;
  connection: "wireless" | "cable" | "bluetooth" | null;
  level: number | null;
  charging: boolean;
  readAt: number | null;
  checkedAt: number | null;
  hours: HourBin[];
  forecast: FPoint[] | null;
  rates: Rates | null;
  learning: { hours: number; needed: number } | null;
  charges: Charge[];
  health: Health;
  lifetime: { since: number | null; useHours: number; charges: number };
  usedTodayHours: number;
  lastCharge: number | null;
  settings: Settings;
  autostart: { enabled: boolean; blocked: boolean };
  pausedUntil: number | null;
  records: number;
  light: boolean;
  version: string;
}

export const api = {
  snapshot: () => invoke<View>("snapshot"),
  refresh: () => invoke<View>("refresh"),
  saveSettings: (settings: Settings) => invoke<View>("save_settings", { settings }),
  setAutostart: (enabled: boolean) => invoke<View>("set_autostart", { enabled }),
  openStartupSettings: () => invoke<void>("open_startup_settings"),
  testNotification: () => invoke<void>("test_notification"),
  exportHistory: () => invoke<{ path: string; rows: number }>("export_history"),
  resetHistory: () => invoke<View>("reset_history"),
  resumeNotifications: () => invoke<View>("resume_notifications"),
  analyze: () => invoke<string>("analyze"),
  trayPreview: (style: TrayStyle) => invoke<string[]>("tray_preview", { style }),
  fit: (height: number) => invoke<void>("fit", { height }),
  hide: () => invoke<void>("hide"),
  onSnapshot: (f: (v: View) => void): Promise<UnlistenFn> => listen<View>("snapshot", e => f(e.payload)),
  onTab: (f: (tab: string) => void): Promise<UnlistenFn> => listen<string>("tab", e => f(e.payload)),
};
