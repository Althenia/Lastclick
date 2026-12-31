//! Flyout colors. Dark and light follow the taskbar, like the tray icon.

use gpui::{Hsla, rgb, rgba};

#[derive(Clone, Copy)]
pub struct Palette {
    pub taskbar: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    pub raised_2: Hsla,
    pub sunken: Hsla,
    /// Selected segment, raised off the sunken track.
    pub seg_on: Hsla,
    pub line: Hsla,
    pub line_2: Hsla,
    pub text: Hsla,
    pub text_2: Hsla,
    pub text_3: Hsla,
    pub accent: Hsla,
    pub accent_ink: Hsla,
    pub accent_soft: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub crit: Hsla,
    pub charge: Hsla,
}

impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Palette {
                taskbar: rgb(0xeef0f5).into(),
                surface: rgb(0xfafafc).into(),
                raised: rgb(0xffffff).into(),
                raised_2: rgb(0xeceef5).into(),
                sunken: rgb(0xeef0f5).into(),
                seg_on: rgb(0xffffff).into(),
                line: rgba(0x10142417).into(),
                line_2: rgba(0x1014242b).into(),
                text: rgb(0x151722).into(),
                text_2: rgb(0x4a4f63).into(),
                text_3: rgb(0x62677b).into(),
                accent: rgb(0x4652cc).into(),
                accent_ink: rgb(0xffffff).into(),
                accent_soft: rgba(0x4652cc1f).into(),
                good: rgb(0x11804f).into(),
                warn: rgb(0x9a5f08).into(),
                crit: rgb(0xc73535).into(),
                charge: rgb(0x0f74b3).into(),
            }
        } else {
            Palette {
                taskbar: rgb(0x1d1e25).into(),
                surface: rgb(0x1f2028).into(),
                raised: rgb(0x2a2c37).into(),
                raised_2: rgb(0x343745).into(),
                sunken: rgb(0x191a21).into(),
                seg_on: rgb(0x343745).into(),
                line: rgba(0xffffff14).into(),
                line_2: rgba(0xffffff26).into(),
                text: rgb(0xeceef4).into(),
                text_2: rgb(0xaeb2c1).into(),
                text_3: rgb(0x8a8fa2).into(),
                accent: rgb(0x9ea8ff).into(),
                accent_ink: rgb(0x10122a).into(),
                accent_soft: rgba(0x9ea8ff29).into(),
                good: rgb(0x5bd6a0).into(),
                warn: rgb(0xf2b84b).into(),
                crit: rgb(0xff7070).into(),
                charge: rgb(0x5cc8ff).into(),
            }
        }
    }

    /// Level color: charging blue, critical red, low amber, otherwise green.
    pub fn level(&self, level: u8, charging: bool, low: u8, critical: u8) -> Hsla {
        if charging {
            self.charge
        } else if level <= critical {
            self.crit
        } else if level <= low {
            self.warn
        } else {
            self.good
        }
    }
}
