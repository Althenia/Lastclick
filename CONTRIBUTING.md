# Contributing

Lastclick is a Rust workspace:

| Path | Contents |
|---|---|
| `crates/core` | `lastclick-core`: the USB HID reader (feature `hid`), reading log, forecast, health and notification rules. Portable; tested without a mouse. |
| `app` | `lastclick`: the tray icon, the GPUI flyout, notifications and Windows integration. |
| `app/tests/screens.rs` | Renders the flyout in every state with simulated readings. |
| `installer/lastclick.nsi` | The per-user NSIS installer. |
| `scripts/windows.ps1` | Checks, release build and installer, as CI runs them. |
| `scripts/smoke.ps1` | Installs, runs and uninstalls the build on a disposable machine. |
| `docs` | User guides and [release notes](docs/release/README.md). |

## Build and run on Windows

You need Rust 1.100 or newer (`rustup update stable`), the Visual Studio C++ build tools with the Windows SDK, and for the installer [NSIS 3](https://nsis.sourceforge.io).

```powershell
cargo run -p lastclick          # debug build with a console for log output
./scripts/windows.ps1           # fmt, clippy, tests, release build, installer and zip in target/dist
```

A debug build reads and writes the same `%LOCALAPPDATA%\Lastclick` folder as an installed copy, and only one copy runs at a time. Quit the installed Lastclick from its tray menu first.

## Checks

CI runs these on Windows for every pull request; run them before you push:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
```

`cargo test` covers the battery decoders, the reading log, forecast, health and notification rules against a simulated mouse, the tray icon renderer and the flyout's wording.

## Working on the flyout from a Mac

The flyout, charts and tray icons compile and render on macOS so they can be reviewed without a Windows machine. Pass the extra GPUI features on the command line; they are not part of the Windows build:

```sh
cargo test -p lastclick --test screens --features gpui_platform/font-kit,gpui_platform/runtime_shaders,gpui_platform/test-support -- /tmp/lastclick-screens
```

This writes one PNG per state and theme (24 images) to the folder you pass. The tray, notifications, registry and HID access are Windows-only and need a Windows run.

## Adding a mouse

Device IDs and protocols live in `crates/core/src/protocol/devices.rs`, copied from [steel-mouse](https://github.com/yurtemre7/steel-mouse). Add new models there first so both projects benefit, then copy the table here.

## Releases

1. Set `version` in the root `Cargo.toml`, write `docs/release/vx.y.z.md` and add it to [docs/release/README.md](docs/release/README.md).
2. Point the Quick start in `README.md` and the version and hashes in `docs/INSTALL-GUIDE.md` at the new release.
3. Merge to `main`, then push a tag `vx.y.z`. CI builds and tests on Windows and publishes the installer and zip with that page as the release notes.
