//! USB HID access. The probing sequence follows yurtemre7/steel-mouse (MIT), which was
//! validated on real hardware: drain stale reports, try the write forms the firmware
//! accepts, then read until a matching reply or a 450 ms deadline. Bluetooth mice are
//! read from Windows instead; see [`crate::bluetooth`].

use crate::bluetooth::{self, STEELSERIES_BLUETOOTH_VENDOR_ID};
use crate::protocol::{
    self, BatteryKind, Connection, STEELSERIES_VENDOR_ID, decode, display_name, get_profile, interface_from_path, is_non_mouse_product,
};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const READ_DEADLINE: Duration = Duration::from_millis(450);
const MAX_PACKETS: usize = 64;

/// The mouse as seen by one poll.
#[derive(Debug, Clone, PartialEq)]
pub enum Poll {
    /// The mouse answered.
    Reading { mouse: Mouse, level: u8, charging: bool },
    /// The receiver is plugged in but the mouse did not answer (usually asleep), or a
    /// Bluetooth mouse is connected but Windows has no level for it yet.
    Asleep { mouse: Mouse },
    /// No supported SteelSeries mouse is connected.
    NoMouse { steelseries_devices: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mouse {
    pub product_id: u16,
    pub name: String,
    pub connection: Connection,
}

struct Active {
    device: HidDevice,
    mouse: Mouse,
    kind: BatteryKind,
}

pub struct Reader {
    api: Option<HidApi>,
    active: Option<Active>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

fn interface_of(info: &DeviceInfo) -> i32 {
    if info.interface_number() >= 0 { info.interface_number() } else { interface_from_path(&info.path().to_string_lossy()).unwrap_or(-1) }
}

fn mouse_for(pid: u16, profile_name: &str) -> Mouse {
    let (name, connection) = display_name(profile_name);
    Mouse { product_id: pid, name, connection }
}

impl Reader {
    pub fn new() -> Self {
        Self { api: HidApi::new().ok(), active: None }
    }

    pub fn poll(&mut self) -> Poll {
        if let Some(active) = &self.active
            && let Some(d) = query(&active.device, active.kind)
        {
            return Poll::Reading { mouse: active.mouse.clone(), level: d.level, charging: d.charging };
        }
        self.active = None;

        let api = match &mut self.api {
            Some(api) => {
                let _ = api.refresh_devices();
                api
            }
            None => match HidApi::new() {
                Ok(api) => self.api.insert(api),
                Err(_) => return Poll::NoMouse { steelseries_devices: 0 },
            },
        };

        let ours: Vec<&DeviceInfo> = api.device_list().filter(|d| d.vendor_id() == STEELSERIES_VENDOR_ID).collect();
        let mut silent: Option<Mouse> = None;

        // Known wireless profiles first, so a keyboard enumerated earlier never wins.
        for info in &ours {
            let pid = info.product_id();
            let Some(profile) = get_profile(STEELSERIES_VENDOR_ID, pid) else { continue };
            let Some(kind) = profile.battery_kind else { continue };
            let iface = interface_of(info);
            if iface >= 0 && iface != profile.endpoint as i32 {
                continue;
            }
            let mouse = mouse_for(pid, profile.name);
            if let Ok(device) = info.open_device(api)
                && let Some(d) = query(&device, kind)
            {
                self.active = Some(Active { device, mouse: mouse.clone(), kind });
                return Poll::Reading { mouse, level: d.level, charging: d.charging };
            }
            silent.get_or_insert(mouse);
        }
        // A receiver that gets no answer is often idle because the mouse is on Bluetooth.
        let ble = connected_bluetooth(api);
        if let Some((mouse, Some(level))) = &ble {
            return Poll::Reading { mouse: mouse.clone(), level: *level, charging: false };
        }
        if let Some(mouse) = silent.or(ble.map(|(m, _)| m)) {
            return Poll::Asleep { mouse };
        }

        // Unlisted SteelSeries mice: try the known command families, never on non-mouse products.
        for info in &ours {
            let pid = info.product_id();
            if get_profile(STEELSERIES_VENDOR_ID, pid).is_some() || is_non_mouse_product(info.product_string()) {
                continue;
            }
            let Ok(device) = info.open_device(api) else { continue };
            for kind in FALLBACK_KINDS {
                if let Some(d) = query(&device, kind) {
                    let mouse = mouse_for(pid, info.product_string().unwrap_or("SteelSeries mouse"));
                    self.active = Some(Active { device, mouse: mouse.clone(), kind });
                    return Poll::Reading { mouse, level: d.level, charging: d.charging };
                }
            }
        }
        Poll::NoMouse { steelseries_devices: ours.len() }
    }

    /// Probe every SteelSeries interface with every known command and record the raw replies.
    /// Used by "Analyze or report a mouse…". Skips non-mouse products, like the reader.
    pub fn diagnose(&mut self) -> Value {
        self.active = None;
        let mut devices = Vec::new();
        if let Some(api) = &mut self.api {
            let _ = api.refresh_devices();
            for info in api.device_list().filter(|d| d.vendor_id() == STEELSERIES_VENDOR_ID) {
                let pid = info.product_id();
                let profile = get_profile(STEELSERIES_VENDOR_ID, pid);
                let mut entry = json!({
                    "product_id": format!("0x{pid:04x}"),
                    "product_name": info.product_string(),
                    "interface": interface_of(info),
                    "usage_page": format!("0x{:04x}", info.usage_page()),
                    "usage": format!("0x{:04x}", info.usage()),
                    "known_profile": profile.as_ref().map(|p| p.name),
                    "probes": [],
                });
                if is_non_mouse_product(info.product_string()) {
                    entry["skipped"] = json!("not a mouse");
                } else if let Ok(device) = info.open_device(api) {
                    let probes: Vec<Value> = FALLBACK_KINDS
                        .iter()
                        .map(|&kind| {
                            let raw = exchange(&device, kind);
                            json!({
                                "kind": format!("{kind:?}"),
                                "raw": raw.as_ref().map(|r| r.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")),
                                "decoded": raw.as_ref().and_then(|r| decode(kind, r)).map(|d| json!({"level": d.level, "charging": d.charging})),
                            })
                        })
                        .collect();
                    entry["probes"] = json!(probes);
                } else {
                    entry["skipped"] = json!("could not open");
                }
                devices.push(entry);
            }
        }
        let bluetooth: Vec<Value> = self
            .api
            .as_ref()
            .map(|api| {
                bluetooth_mice(api)
                    .into_iter()
                    .map(|(hid, b)| {
                        json!({
                            "product_id": format!("0x{:04x}", hid.product_id),
                            "known_profile": get_profile(STEELSERIES_VENDOR_ID, hid.product_id).map(|p| p.name),
                            "name": b.as_ref().and_then(|b| b.name.clone()),
                            "battery": b.as_ref().and_then(|b| b.level),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({ "tool": "Lastclick diagnostic", "version": 2, "devices": devices, "bluetooth": bluetooth })
    }
}

/// Connected SteelSeries Bluetooth mice, one entry per mouse. A HID collection is listed only
/// while the mouse is connected, so a paired mouse that is off or on its receiver is absent.
fn bluetooth_mice(api: &HidApi) -> Vec<(bluetooth::GattHid, Option<bluetooth::BleBattery>)> {
    let mut seen: Vec<bluetooth::GattHid> = Vec::new();
    for info in api.device_list() {
        if let Some(hid) = bluetooth::parse_hid_path(&info.path().to_string_lossy())
            && hid.vendor_id == STEELSERIES_BLUETOOTH_VENDOR_ID
            && !seen.iter().any(|s| s.address == hid.address)
        {
            seen.push(hid);
        }
    }
    seen.into_iter()
        .map(|hid| {
            let b = bluetooth::battery(&hid.address);
            (hid, b)
        })
        .collect()
}

/// The first connected Bluetooth mouse and its level, if Windows has one.
fn connected_bluetooth(api: &HidApi) -> Option<(Mouse, Option<u8>)> {
    let (hid, b) = bluetooth_mice(api).into_iter().next()?;
    // Bluetooth product IDs match the mouse's wired ID, so the wired profile names it.
    let name = get_profile(STEELSERIES_VENDOR_ID, hid.product_id)
        .map(|p| display_name(p.name).0)
        .or_else(|| b.as_ref().and_then(|b| b.name.clone()))
        .unwrap_or_else(|| "SteelSeries mouse".into());
    Some((Mouse { product_id: hid.product_id, name, connection: Connection::Bluetooth }, b.and_then(|b| b.level)))
}

const FALLBACK_KINDS: [BatteryKind; 5] = [
    BatteryKind::DirectAerox { command: 0xD2 },
    BatteryKind::DirectAerox { command: 0x92 },
    BatteryKind::AeroxPrime { command: 0xD2 },
    BatteryKind::AeroxPrime { command: 0x92 },
    BatteryKind::Rival3Or650,
];

fn request(kind: BatteryKind) -> Vec<u8> {
    match kind {
        BatteryKind::AeroxPrime { command } | BatteryKind::DirectAerox { command } => vec![0x00, command],
        BatteryKind::Rival3Or650 => vec![0x00, 0xAA, 0x01],
    }
}

fn send(device: &HidDevice, short: &[u8]) -> bool {
    let mut long = [0u8; 65];
    long[..short.len()].copy_from_slice(short);
    device.write(short).is_ok()
        || device.write(&long).is_ok()
        || device.write(&long[..64]).is_ok()
        || device.send_feature_report(short).is_ok()
}

fn drain(device: &HidDevice) {
    let mut buf = [0u8; 64];
    while device.read_timeout(&mut buf, 0).unwrap_or(0) > 0 {}
}

/// Up to three attempts; returns the decoded reply.
fn query(device: &HidDevice, kind: BatteryKind) -> Option<protocol::Decoded> {
    for _ in 0..3 {
        drain(device);
        if !send(device, &request(kind)) {
            continue;
        }
        let deadline = Instant::now() + READ_DEADLINE;
        let mut res = [0u8; 64];
        for _ in 0..MAX_PACKETS {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match device.read_timeout(&mut res, left.as_millis().min(150) as i32) {
                Ok(n) if n >= 2 => {
                    if let Some(d) = decode(kind, &res[..n]) {
                        return Some(d);
                    }
                }
                Ok(0) => continue,
                _ => break,
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

/// One request, first non-empty reply as raw bytes.
fn exchange(device: &HidDevice, kind: BatteryKind) -> Option<Vec<u8>> {
    drain(device);
    if !send(device, &request(kind)) {
        return None;
    }
    let mut res = [0u8; 64];
    match device.read_timeout(&mut res, READ_DEADLINE.as_millis() as i32) {
        Ok(n) if n > 0 => Some(res[..n].to_vec()),
        _ => None,
    }
}
