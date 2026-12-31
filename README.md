# SteelMouse

Windows tray app for SteelSeries wireless mice. It shows the battery level in the tray, forecasts when the mouse will run out at your usual pace, keeps a history of charges, and estimates battery health over months. It reads the mouse over USB HID and does not need SteelSeries GG. Device support and the HID protocol come from [steel-mouse](https://github.com/yurtemre7/steel-mouse).

Windows 10 and 11 only.

## What it does

- **Tray icon**: mouse, number or ring style, rendered at the system icon size and colored by level. Right-click for Refresh, Pause notifications, Settings, Analyze and Quit.
- **Now**: level, "lasts until" forecast, and a chart you can drag to see the likely level at a given time, with a range.
- **History**: 24 hours, 7 days or 30 days of readings and the last charges.
- **Health**: hours of use per full charge, compared with your first charges. It is labeled an estimate and appears after 3 complete discharges.
- **Notifications**: low and critical alerts, fully charged, and an evening reminder when tomorrow's usual use would cross your low alert. Held during full-screen games.
- **Start with Windows**: per-user Run key, no administrator rights. The switch reports when Windows Settings › Apps › Startup has turned it off.

Readings stay on the PC in `%LOCALAPPDATA%\com.althenia.steelmouse\readings.csv`. Settings › Data exports them as CSV.

## Install

Download `SteelMouse_*_x64-setup.exe` from the latest successful [Windows workflow run](../../actions/workflows/windows.yml) (artifact **SteelMouse-setup**) and run it. It installs for the current user.

## Build

Requirements: Windows, [Rust](https://rustup.rs) stable, [Bun](https://bun.sh) 1.5, and the Visual Studio C++ build tools.

```powershell
cd app/ui
bun install
bun run tauri dev     # run with the Vite dev server
bun run tauri build   # NSIS installer in target/release/bundle/nsis
```

Checks, as CI runs them:

```powershell
cd app/ui; bun run test; bun run build; cd ../..
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

## Layout

| Path | Contents |
|---|---|
| `crates/core` | `steelmouse-core`: HID reader (feature `hid`), reading log, analysis, forecast, health, alerts. Portable and tested without a mouse. |
| `app` | `steelmouse`: the Tauri 2 shell: tray, flyout window, notifications, registry. |
| `app/ui` | Flyout UI: Solid 2, Vite, TypeScript, built with Bun. |

## Unsupported mouse?

Settings › Data › **Analyze or report a mouse…** saves a diagnostic JSON to Downloads. Attach it to an issue.

## License

MIT. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
