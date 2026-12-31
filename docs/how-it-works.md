# How Lastclick works

SteelSeries mice report two things through the 2.4 GHz receiver or the USB cable: a battery percentage and whether they are charging. Everything else Lastclick shows is worked out from a log of those readings.

Over Bluetooth, Lastclick takes the battery level Windows already reads from the mouse, the same number Settings › Bluetooth & devices shows. Bluetooth does not say whether the mouse is charging; plug in the cable and Lastclick reads it over USB instead. If both the receiver and Bluetooth are connected, the receiver wins when the mouse answers it.

## Readings

Lastclick asks the mouse for its battery every 5 minutes by default (Settings › Readings and forecast). A sleeping mouse often does not answer; the flyout then shows the last reading and says when it was taken.

Each change of level or state, and a heartbeat every 30 minutes, is appended to `%LOCALAPPDATA%\Lastclick\readings.csv`. Time when Lastclick was not running, or the PC was off, is treated as unknown and never counted as use.

## Forecast

The forecast steps forward an hour at a time for up to 14 days:

- **Drain in use** is how many percent the battery loses per hour the mouse is awake, measured over the last 7, 14 or 30 days.
- **Daily rhythm** is how much of each hour of the day you usually use the mouse. With *Follow my daily rhythm* on, the forecast drains fast in your usual hours and barely at night. With it off, it drains at your average rate per day.
- **Likely range** widens with how much your daily use varies.

The forecast appears after about a day of normal use. Until then the Now tab says *Learning your usage*.

## Health

Health compares how long a full charge lasts now with how long it lasted when tracking began. Every discharge of at least 30 points that ends in a charge is timed in hours awake and scaled to a full charge. Health is your latest five charges against your first five, and needs at least 3 complete discharges.

RGB lighting, polling rate and cable use change the result, so treat it as a trend. The flyout labels it *Estimate*.

## Notifications

| Notification | When |
|---|---|
| Low battery | Once, when the level falls to your low alert (20% by default). Again only after the mouse charges or rises back above it. |
| Critical | At your critical level (10%), repeated every 30 minutes until you plug in. |
| Fully charged | When charging reaches 100%. |
| Evening reminder | At the hour you pick, if tomorrow's usual use would take the battery below your low alert. |

*Snooze 1 hour* on a low or critical notification brings it back in an hour if it is still true. *Pause notifications for 1 hour* in the tray menu holds all of them. With *Hold during full-screen games* on, alerts wait until you leave the game.

## Files

| Path | Contents |
|---|---|
| `%LOCALAPPDATA%\Programs\Lastclick` | The app, installed for the current user. |
| `%LOCALAPPDATA%\Lastclick\settings.json` | Settings. |
| `%LOCALAPPDATA%\Lastclick\readings.csv` | The reading log. |
| `%LOCALAPPDATA%\Lastclick\diagnostics` | Reports saved by *Analyze or report a mouse…*. |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Lastclick` | Start with Windows. |

Uninstalling removes the app, its shortcut and the startup entry, and keeps `%LOCALAPPDATA%\Lastclick` so a reinstall keeps your history. Delete that folder to remove the history too.
