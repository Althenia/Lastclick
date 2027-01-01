# <img src="app/icons/128x128.png" width="40" height="40" align="absmiddle" alt=""> Lastclick

[![Releases](https://img.shields.io/github/v/release/Althenia/Lastclick?style=flat&color=22B77C)](https://github.com/Althenia/Lastclick/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](./LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%2010%20%7C%2011%20x64-22B77C)

**SteelSeries wireless mouse battery in the Windows tray.** Lastclick shows the level at a glance, tells you when the mouse will run out at your usual pace, keeps a history of charges and tracks battery health over months. It does not need SteelSeries GG.

<p align="center">
  <img src="./docs/images/flyout-now-dark.png" alt="The Lastclick flyout in dark mode with sample readings: a 61% ring, &quot;Lasts until ~Sat 11:00&quot;, and a forecast chart with the 20% alert line." width="320">
  <img src="./docs/images/flyout-health-light.png" alt="The Health tab in light mode with sample readings: 94% estimated health, hours of use per charge for 11 charges against the first five." width="320">
</p>

## Who it is for

Lastclick is for people who use a SteelSeries wireless mouse on Windows and want to charge it before it dies, not after.

- It reads the mouse through its 2.4 GHz receiver, the USB cable or Bluetooth.
- The forecast learns when you use the mouse, so a quiet night does not count as drain.
- Notifications warn at your low and critical levels, remind you the evening before a day that would run out, and wait while you play full screen.
- Readings stay on your PC in one CSV file. Nothing is uploaded.

## Quick start

Download `Lastclick-0.1.0-x64-setup.exe` from [Lastclick 0.1.0](https://github.com/Althenia/Lastclick/releases/tag/v0.1.0) and run it. It installs for your user only, so Windows does not ask for administrator rights. The installer is not code-signed, so check its SHA-256 first; the [installation guide](docs/INSTALL-GUIDE.md) shows how.

Lastclick opens above the tray and adds itself to your startup apps.

| Do this | With |
| --- | --- |
| Open the flyout | Click the tray icon |
| Refresh, pause notifications or quit | Right-click the tray icon |
| See the likely level at a time | Drag the forecast chart, or press the arrow keys |
| Change alerts, icon style or startup | **Settings** tab |
| Close the flyout | Esc, or click elsewhere |

## Documentation

| Page | Covers |
| --- | --- |
| [Installation](docs/INSTALL-GUIDE.md) | Download checks, install, portable copy, update, uninstall and problems |
| [Using Lastclick](docs/USING.md) | The tray icon, each tab and every setting |
| [How it works](docs/how-it-works.md) | Readings, forecast, health, notifications and files |
| [Release notes](docs/release/README.md) | What changed in each version |
| [Documentation index](docs/README.md) | Every page |

## Build from source

On Windows with Git, Rust 1.100 or later, the Visual Studio C++ build tools and NSIS 3, run `.\scripts\windows.ps1`. It writes the installer and portable zip to `target\dist`. See [CONTRIBUTING.md](./CONTRIBUTING.md).

## License

Lastclick is licensed under the MIT License. See [LICENSE](./LICENSE) for the text and [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) for the code from [steel-mouse](https://github.com/yurtemre7/steel-mouse) (MIT) and [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) (Apache 2.0) it includes. SteelSeries is a trademark of its owner; Lastclick is not affiliated with SteelSeries.
