# Lastclick

SteelSeries wireless mouse battery in the Windows tray. Lastclick shows the level at a glance, tells you when the mouse will run out at your usual pace, keeps a history of charges and tracks battery health over months. It reads the mouse through its 2.4 GHz receiver, the USB cable or Bluetooth, and does not need SteelSeries GG. Device support and the battery protocol come from [steel-mouse](https://github.com/yurtemre7/steel-mouse).

Windows 10 and 11, x64. Readings stay on your PC.

## Install

1. Download `Lastclick-<version>-x64-setup.exe` from the [latest release](https://github.com/Althenia/Lastclick/releases/latest).
2. Run it. It installs for your user only, so no administrator prompt appears.
3. Lastclick opens above the tray and adds itself to your startup apps. Click the tray icon to open it again.

Prefer no installer? The release also has `Lastclick-<version>-x64-portable.zip`: unzip it anywhere and run `lastclick.exe`.

## Use

- **Tray icon**: left-click opens the flyout; right-click for Refresh now, Pause notifications for 1 hour, Settings, Analyze or report a mouse, and Quit. Pick a mouse, number or ring icon in Settings › Tray icon.
- **Now**: the level, when it lasts until, and a forecast chart. Drag the chart, use the arrow keys, or pick a night to see the likely level then.
- **History**: 24 hours, 7 days or 30 days of readings and your recent charges.
- **Health**: hours of use per full charge compared with your first charges. It appears after 3 complete discharges and is labeled an estimate.
- **Settings**: alert levels, an evening reminder, full-screen hold, how often to read the mouse, Start with Windows, and CSV export.

[How Lastclick works](docs/how-it-works.md) explains the forecast, the health estimate, every notification and where files are kept.

## Mouse not found?

Plug in the 2.4 GHz receiver, connect the USB cable or pair the mouse in Windows Settings › Bluetooth & devices, then choose **Check again**; otherwise Lastclick finds it at the next reading, every 5 minutes by default. If your mouse is still not listed, choose **Analyze or report a mouse…** in the tray menu. Lastclick saves a diagnostic report and shows it in Explorer; attach it to an issue at [steel-mouse](https://github.com/yurtemre7/steel-mouse/issues) so the model can be added.

## Build from source

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). Lastclick includes code from steel-mouse (MIT) and draws its window with GPUI (Apache 2.0); see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). SteelSeries is a trademark of its owner; Lastclick is not affiliated with SteelSeries.
