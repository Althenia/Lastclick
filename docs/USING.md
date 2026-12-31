# Using Lastclick

## The tray icon

The icon shows the battery at a glance. Pick its look in Settings › Tray icon: a **Mouse** that fills up, the **Number**, or a **Ring**. With **Color by level** on, it turns amber below your low alert and red at critical. Hover over it for the level and how long it lasts.

Click the icon to open the flyout. Right-click it for:

| Item | Does |
| --- | --- |
| Open Lastclick | Opens the flyout on the Now tab |
| Refresh now | Reads the mouse at once |
| Pause notifications for 1 hour | Holds every notification; choose it again to resume |
| Settings | Opens the flyout on the Settings tab |
| Analyze or report a mouse… | Saves a diagnostic report and shows it in Explorer |
| Quit Lastclick | Stops Lastclick until you start it again |

The flyout closes when you click elsewhere or press Esc. Tab and Shift+Tab move between controls.

## Now

The ring shows the level and the line beside it says when the mouse lasts until at your usual pace, and when it crosses your low alert.

**Will it last?** shows the coming days. Pick a night above the chart, drag across it, or use the arrow keys to read the likely level at that time, with a range. The dashed line is your low alert.

For the first day Lastclick says **Learning your usage** and shows what it has read so far. The forecast appears after about a day of normal use.

## History

Choose **24 hours**, **7 days** or **30 days**. Shaded bands are charges. Gaps are times Lastclick was not running or the mouse was off. The charges in that range are listed below the chart with the level each one started and ended at.

## Health

Health compares how long a full charge lasts now with your first charges, in hours of use. It appears after 3 complete discharges and is labeled **Estimate**: lighting, polling rate and cable use all change it. **How health is measured** explains the details.

## Settings

| Group | Settings |
| --- | --- |
| Notifications | Low and critical alert levels, the evening forecast reminder and its hour, fully charged, hold during full-screen games, sound, and **Send a test notification** |
| Tray icon | Style and color by level |
| Readings and forecast | How often to read the mouse (1 min to 1 h), follow my daily rhythm, and how many days to learn from |
| Startup | Start with Windows and start in the tray |
| Data | **Export history (CSV)** to Downloads, and **Reset history…** |

Changes apply at once. If Windows Settings › Apps › Startup has turned Lastclick off, the Startup group says so and **Open Startup apps** takes you there.

## Notifications

Low and critical notifications offer **Snooze 1 hour**. With **Hold during full-screen games** on, they arrive when you leave the game. Windows Do not disturb always wins. [How it works](how-it-works.md#notifications) lists when each one is sent.

## Unsupported mouse

If your SteelSeries mouse is connected but not found, choose **Analyze or report a mouse…** in the tray menu or **Report an unsupported mouse…** on the Now tab. Lastclick saves a report to `%LOCALAPPDATA%\Lastclick\diagnostics` and shows it in Explorer. Attach it to an issue at [steel-mouse](https://github.com/yurtemre7/steel-mouse/issues), where Lastclick's device list comes from.
