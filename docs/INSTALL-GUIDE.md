# Lastclick 0.1.0 installation

Lastclick runs on Windows 10 and 11, x64. Download it from the [release page](https://github.com/Althenia/Lastclick/releases/tag/v0.1.0).

| File | What it is |
| --- | --- |
| `Lastclick-0.1.0-x64-setup.exe` | Installer for the current user |
| `Lastclick-0.1.0-x64-portable.zip` | `lastclick.exe` and its license files, no installer |

## Check the download

The files are not code-signed, so Windows SmartScreen may warn before the installer runs. Compare the SHA-256 hash of your download with the one below, or with the digest shown next to the file on the release page. Stop on a mismatch.

```powershell
Get-FileHash .\Lastclick-0.1.0-x64-setup.exe -Algorithm SHA256
```

| File | SHA-256 |
| --- | --- |
| `Lastclick-0.1.0-x64-setup.exe` | `fb12c6a92709099923b0be7751f96a1fafa389b6b38391c683c92d040be35ea5` |
| `Lastclick-0.1.0-x64-portable.zip` | `e4fee2aff24e721aec58f0f820516c11f0d66f8d95e138e3ac29febf7df0fc52` |

A matching hash shows the file is the one published; it does not show who built it.

## Install

Run `Lastclick-0.1.0-x64-setup.exe`. It installs to `%LOCALAPPDATA%\Programs\Lastclick`, adds Lastclick to the Start menu and offers to start it. No administrator rights are needed. For an unattended install, add `/S`.

On first start Lastclick opens above the tray and turns on **Start with Windows**. After that it starts at sign-in with only the tray icon showing.

**Portable copy:** extract `Lastclick-0.1.0-x64-portable.zip` anywhere and run `lastclick.exe`. It uses the same data folder as an installed copy. While Start with Windows is on, it starts whichever copy you ran last. Only one copy runs at a time; starting a second one opens the flyout of the first.

## Update

Install the newer version over the old one. The installer closes a running Lastclick first. Settings and history stay.

## Uninstall

Uninstall Lastclick in Windows Settings › Apps › Installed apps. This removes the app, its Start menu shortcut and its startup entry. Your settings and reading history stay in `%LOCALAPPDATA%\Lastclick`, so a reinstall picks up where you left off. Delete that folder to remove them too.

For a portable copy, quit Lastclick from its tray menu, turn off **Start with Windows** in Settings first, then delete the folder.

## Problems

| Problem | What to check |
| --- | --- |
| "No SteelSeries wireless mouse found" | Plug in the receiver, connect the cable or pair the mouse in Settings › Bluetooth & devices, then choose **Check again**. If your model is still not found, see [Unsupported mouse](USING.md#unsupported-mouse). |
| The mouse shows as asleep | Move or click it, then choose **Check again**. A sleeping mouse does not answer the receiver. |
| The Bluetooth level looks old | Over Bluetooth, Lastclick shows the level Windows last read from the mouse. Moving the mouse usually updates it. |
| No notifications | Check Windows Settings › System › Notifications for Lastclick and Do not disturb. **Send a test notification** in Settings tries one. |
| Start with Windows shows as turned off | Windows Settings › Apps › Startup has turned Lastclick off. Turn it on there; **Open Startup apps** in Settings goes straight to the page. |
| The tray icon is hidden | Drag it from the overflow menu (^) onto the taskbar, or turn it on in Settings › Personalization › Taskbar › Other system tray icons. |
