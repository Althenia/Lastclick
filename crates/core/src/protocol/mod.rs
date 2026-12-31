//! SteelSeries battery report decoders.
//!
//! Ported from yurtemre7/steel-mouse (MIT, Copyright (c) 2023 Emre Yurtseven).
//! The decoders are pure so they can be tested without a device.

pub mod devices;

pub use devices::{BatteryKind, MouseProfile, get_profile};

pub const STEELSERIES_VENDOR_ID: u16 = 0x1038;
const CHARGING_FLAG: u8 = 0x80;

/// A decoded battery report: percentage and charging flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoded {
    pub level: u8,
    pub charging: bool,
}

/// True when `res` is a reply to `command` (with or without a report ID prefix).
pub fn is_matching_aerox_response(res: &[u8], command: u8) -> bool {
    res.len() >= 2 && (res[0] == command || (res[0] == 0x00 && res.len() >= 3 && res[1] == command))
}

fn aerox_battery_byte(res: &[u8]) -> u8 {
    if res.len() >= 4 && res[0] == 0x00 && res[2] == 0x00 {
        res[3] // [0x00, cmd, 0x00, battery, ...]
    } else if res.len() >= 3 && (res[1] == 0x00 || res[0] == 0x00) {
        res[2] // [cmd, 0x00, battery, ...] or [0x00, cmd, battery, ...]
    } else {
        res[1] // [cmd, battery]
    }
}

/// Aerox 3/5/9 and Prime family. Values 1..=21 are a 5% scale; larger values are percentages.
pub fn decode_aerox_prime(res: &[u8]) -> Option<Decoded> {
    if res.len() < 2 {
        return None;
    }
    let byte = aerox_battery_byte(res);
    let raw = byte & !CHARGING_FLAG;
    if byte == 0 || raw == 0 || raw > 100 {
        return None;
    }
    let level = if raw > 21 { raw } else { ((raw - 1) as u16 * 5).min(100) as u8 };
    Some(Decoded { level, charging: byte & CHARGING_FLAG != 0 })
}

/// Aerox 3 Gen 2 and Rival Pro: the byte is a direct percentage.
pub fn decode_direct_aerox(res: &[u8]) -> Option<Decoded> {
    if res.len() < 2 {
        return None;
    }
    let byte = aerox_battery_byte(res);
    let raw = byte & !CHARGING_FLAG;
    if byte == 0 || raw == 0 || raw > 100 {
        return None;
    }
    Some(Decoded { level: raw, charging: byte & CHARGING_FLAG != 0 })
}

/// Rival 3 Wireless and Rival 650 (`[0xAA, 0x01]` query).
pub fn decode_rival3_650(res: &[u8]) -> Option<Decoded> {
    if res.len() < 2 || res.iter().all(|&b| b == 0) {
        return None;
    }
    let (level, charging) = if res[0] == 0xAA {
        if res.len() >= 4 && res[1] == 0x01 {
            (res[2], res[3] != 0)
        } else if res.len() >= 3 {
            (res[1], res[2] != 0)
        } else {
            return None;
        }
    } else if res[0] == 0x00 && res.len() >= 3 && res[1] == 0xAA {
        if res.len() >= 5 && res[2] == 0x01 {
            (res[3], res[4] != 0)
        } else if res.len() >= 4 {
            (res[2], res[3] != 0)
        } else {
            return None;
        }
    } else if res[0] == 0x00 && res.len() >= 4 {
        (res[1], res[3] != 0)
    } else if res.len() >= 3 {
        (res[0], res[2] != 0)
    } else if res[0] == 0x00 {
        (res[1], false)
    } else {
        (res[0], false)
    };
    if level == 0 || level > 100 {
        return None;
    }
    Some(Decoded { level, charging })
}

/// Decode a reply for a known battery kind.
pub fn decode(kind: BatteryKind, res: &[u8]) -> Option<Decoded> {
    match kind {
        BatteryKind::AeroxPrime { command } => {
            if is_matching_aerox_response(res, command) {
                decode_aerox_prime(res)
            } else {
                None
            }
        }
        BatteryKind::DirectAerox { command } => {
            if is_matching_aerox_response(res, command) {
                decode_direct_aerox(res)
            } else {
                None
            }
        }
        BatteryKind::Rival3Or650 => decode_rival3_650(res),
    }
}

/// Keyboards, headsets and other non-mouse SteelSeries products must never be probed blindly.
pub fn is_non_mouse_product(product_name: Option<&str>) -> bool {
    let Some(name) = product_name else { return false };
    let lower = name.to_lowercase();
    const KEYWORDS: &[&str] = &[
        "apex",
        "arctis",
        "nova",
        "alias",
        "arena",
        "stratus",
        "nimbus",
        "gamedac",
        "qck",
        "keyboard",
        "headset",
        "microphone",
        "speaker",
        "controller",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// Interface number from a Windows HID path (`...&mi_03...` or `...&col03...`).
pub fn interface_from_path(path: &str) -> Option<i32> {
    let lower = path.to_lowercase();
    for tag in ["mi_", "col"] {
        if let Some(pos) = lower.find(tag) {
            let digits: String = lower[pos + tag.len()..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if let Ok(n) = i32::from_str_radix(&digits, 16) {
                return Some(n);
            }
        }
    }
    None
}

/// Short display name and connection for a profile name such as
/// "SteelSeries Aerox 5 Wireless (2.4 GHz wireless mode)".
pub fn display_name(profile_name: &str) -> (String, Connection) {
    let lower = profile_name.to_lowercase();
    let connection = if lower.contains("wired mode") {
        Connection::Cable
    } else if lower.contains("bluetooth") {
        Connection::Bluetooth
    } else {
        Connection::Wireless
    };
    let mut name = profile_name.trim();
    if let Some(i) = name.find(" (") {
        name = &name[..i];
    }
    let name = name.strip_prefix("SteelSeries ").unwrap_or(name);
    (name.to_string(), connection)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Connection {
    Wireless,
    Cable,
    Bluetooth,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(level: u8, charging: bool) -> Option<Decoded> {
        Some(Decoded { level, charging })
    }

    #[test]
    fn aerox_prime_windows_and_short_forms() {
        assert_eq!(decode_aerox_prime(&[0x00, 0x15, 21]), d(100, false));
        assert_eq!(decode_aerox_prime(&[0x00, 0x15, 18]), d(85, false));
        assert_eq!(decode_aerox_prime(&[0x00, 0x15, 11 | 0x80]), d(50, true));
        assert_eq!(decode_aerox_prime(&[0x00, 0x15, 0]), None);
        assert_eq!(decode_aerox_prime(&[210, 18, 0, 49, 46, 52, 0, 0]), d(85, false));
        assert_eq!(decode_aerox_prime(&[210, 72, 0, 0, 0, 0, 0, 0]), d(72, false));
        assert_eq!(decode_aerox_prime(&[0x15, 18]), d(85, false));
        assert_eq!(decode_aerox_prime(&[0x15, 11 | 0x80]), d(50, true));
    }

    #[test]
    fn direct_aerox_and_rival_pro() {
        assert_eq!(decode_direct_aerox(&[210, 72, 0, 0]), d(72, false));
        assert_eq!(decode_direct_aerox(&[210, 72 | 0x80, 0, 0]), d(72, true));
        assert_eq!(decode_direct_aerox(&[0x92, 0x00, 29, 0x01, 100]), d(29, false));
        assert_eq!(decode_direct_aerox(&[0x00, 0x92, 0x00, 4, 0x01, 100]), d(4, false));
    }

    #[test]
    fn rejects_keyboard_nack_and_out_of_range() {
        for res in [&[0xD2u8, 0xFF, 0, 0, 0, 0, 0, 0][..], &[0x00, 0xD2, 0xFF, 0, 0], &[0xD2, 0x00, 0xFF, 0x00]] {
            assert_eq!(decode_direct_aerox(res), None);
            assert_eq!(decode_aerox_prime(res), None);
        }
        for b in [0x7F, 101, 0x80] {
            assert_eq!(decode_direct_aerox(&[0xD2, b, 0]), None);
            assert_eq!(decode_aerox_prime(&[0xD2, b, 0]), None);
        }
    }

    #[test]
    fn rival_formats() {
        assert_eq!(decode_rival3_650(&[0x00, 75, 0, 0]), d(75, false));
        assert_eq!(decode_rival3_650(&[0x00, 90, 0, 1]), d(90, true));
        assert_eq!(decode_rival3_650(&[75, 0, 0]), d(75, false));
        assert_eq!(decode_rival3_650(&[0x5A, 0, 0, 0, 0, 0, 0, 0]), d(90, false));
        assert_eq!(decode_rival3_650(&[0xAA, 0x01, 80, 0]), d(80, false));
        assert_eq!(decode_rival3_650(&[0x00, 0xAA, 0x01, 80, 1]), d(80, true));
        assert_eq!(decode_rival3_650(&[0, 0, 0, 0]), None);
        assert_eq!(decode_rival3_650(&[0x00, 150, 0, 0]), None);
    }

    #[test]
    fn ignores_interleaved_rgb_packets() {
        let rgb = [0x61u8, 0x00, 0x31, 0x31, 0x2E, 0x34, 0x00, 0x00];
        assert!(!is_matching_aerox_response(&rgb, 0xD2));
        assert_eq!(decode(BatteryKind::AeroxPrime { command: 0xD2 }, &rgb), None);
        assert!(is_matching_aerox_response(&[0x00, 0xD2, 18, 0], 0xD2));
        assert!(!is_matching_aerox_response(&[0xD2, 18, 0, 0], 0x92));
    }

    #[test]
    fn non_mouse_filter() {
        assert!(is_non_mouse_product(Some("SteelSeries Apex Pro TKL Gen 3")));
        assert!(is_non_mouse_product(Some("SteelSeries Arctis Nova Pro Wireless")));
        assert!(is_non_mouse_product(Some("SteelSeries QcK Prism")));
        assert!(!is_non_mouse_product(Some("SteelSeries Aerox 3 Wireless")));
        assert!(!is_non_mouse_product(None));
    }

    #[test]
    fn interface_numbers_from_windows_paths() {
        assert_eq!(interface_from_path(r"\\?\HID#VID_1038&PID_1838&MI_03#7&1a2b"), Some(3));
        assert_eq!(interface_from_path(r"\\?\hid#vid_1038&pid_1726&mi_00&col02#8"), Some(0));
        assert_eq!(interface_from_path(r"\\?\hid#vid_1038&pid_1726#8"), None);
    }

    #[test]
    fn display_names() {
        assert_eq!(display_name("SteelSeries Aerox 5 Wireless (2.4 GHz wireless mode)"), ("Aerox 5 Wireless".into(), Connection::Wireless));
        assert_eq!(display_name("SteelSeries Rival 3 Wireless (wired mode)").1, Connection::Cable);
        assert_eq!(display_name("Prime Mini").0, "Prime Mini");
    }

    #[test]
    fn captured_aerox3_fixture_decodes_to_85() {
        let raw = include_str!("../../tests/fixtures/captured_mouse.json");
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let d2 = v.as_array().unwrap().iter().find(|x| x["command"] == "0xD2").unwrap();
        let bytes: Vec<u8> = d2["raw_bytes"].as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect();
        let kind = get_profile(STEELSERIES_VENDOR_ID, 0x1838).unwrap().battery_kind.unwrap();
        assert_eq!(decode(kind, &bytes), d(85, false));
    }
}
