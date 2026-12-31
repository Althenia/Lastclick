//! Bluetooth mice. Over Bluetooth a SteelSeries mouse is a HID-over-GATT device with the
//! SteelSeries Bluetooth vendor ID, and Windows keeps the level from its standard Battery
//! Service as a property of the mouse's Bluetooth LE device node. Lastclick reads that
//! property instead of talking to the mouse: Windows already listens for level changes.

/// SteelSeries ApS in the Bluetooth SIG company list. USB devices use 0x1038.
pub const STEELSERIES_BLUETOOTH_VENDOR_ID: u16 = 0x0111;

/// A Bluetooth HID collection, from its device path, for example
/// `\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020111_PID&183a_REV&0109_c1f8b54b9a28&Col01#…`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GattHid {
    pub vendor_id: u16,
    pub product_id: u16,
    /// Bluetooth address, 12 lowercase hex digits.
    pub address: String,
}

fn hex_after(s: &str, key: &str, len: usize) -> Option<String> {
    let i = s.find(key)? + key.len();
    let v = s.get(i..i + len)?;
    v.chars().all(|c| c.is_ascii_hexdigit()).then(|| v.to_string())
}

/// Parses a HID-over-GATT device path; `None` for USB and other paths.
pub fn parse_hid_path(path: &str) -> Option<GattHid> {
    let p = path.to_ascii_lowercase();
    if !p.contains("{00001812-0000-1000-8000-00805f9b34fb}") {
        return None;
    }
    // `vid&02xxxx`: source 02 is the Bluetooth SIG list, then the 16-bit company ID.
    let vendor_id = u16::from_str_radix(&hex_after(&p, "_vid&02", 4)?, 16).ok()?;
    let product_id = u16::from_str_radix(&hex_after(&p, "_pid&", 4)?, 16).ok()?;
    let rev = p.find("_rev&")? + "_rev&".len();
    let address = hex_after(&p[rev..], "_", 12)?;
    Some(GattHid { vendor_id, product_id, address })
}

/// Battery level and Windows' name for the Bluetooth mouse at `address`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleBattery {
    pub level: Option<u8>,
    pub name: Option<String>,
}

#[cfg(windows)]
pub fn battery(address: &str) -> Option<BleBattery> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
        CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_FriendlyName, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING};
    use windows_sys::Win32::Foundation::DEVPROPKEY;
    use windows_sys::core::GUID;

    // DEVPKEY_Bluetooth_Battery: the Battery Service level, 0–100. Not in the Windows SDK headers.
    const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let filter = wide("BTHLE");
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0u32;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), flags) } != CR_SUCCESS || len == 0 {
        return None;
    }
    let mut list = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), list.as_mut_ptr(), len, flags) } != CR_SUCCESS {
        return None;
    }
    let want = format!("bthle\\dev_{address}\\");
    let id = list.split(|&c| c == 0).map(String::from_utf16_lossy).find(|id| id.to_ascii_lowercase().starts_with(&want))?;

    let mut node = 0u32;
    if unsafe { CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    let property = |key: &DEVPROPKEY, want_type: u32| -> Option<Vec<u8>> {
        let mut ty = 0u32;
        let mut buf = vec![0u8; 512];
        let mut size = buf.len() as u32;
        let ok = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut ty, buf.as_mut_ptr(), &mut size, 0) } == CR_SUCCESS;
        (ok && ty == want_type).then(|| {
            buf.truncate(size as usize);
            buf
        })
    };
    let level = property(&BATTERY, DEVPROP_TYPE_BYTE).and_then(|b| b.first().copied()).filter(|&l| l <= 100);
    let name = property(&DEVPKEY_Device_FriendlyName, DEVPROP_TYPE_STRING).map(|b| {
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&c| c != 0).collect();
        String::from_utf16_lossy(&units)
    });
    Some(BleBattery { level, name })
}

#[cfg(not(windows))]
pub fn battery(_address: &str) -> Option<BleBattery> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_an_aerox_3_over_bluetooth() {
        let path = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020111_PID&183a_REV&0109_c1f8b54b9a28&Col01#a&1492bd10&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
        assert_eq!(
            parse_hid_path(path),
            Some(GattHid { vendor_id: STEELSERIES_BLUETOOTH_VENDOR_ID, product_id: 0x183a, address: "c1f8b54b9a28".into() })
        );
        // Device Manager shows the same collection in upper case.
        let upper = r"HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&020111_PID&183A_REV&0109_C1F8B54B9A28&COL02\A&1492BD10&0&0001";
        assert_eq!(parse_hid_path(upper).unwrap().address, "c1f8b54b9a28");
    }

    #[test]
    fn ignores_usb_and_other_bluetooth_paths() {
        assert_eq!(parse_hid_path(r"\\?\HID#VID_1038&PID_1838&MI_03#7&1a2b&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"), None);
        // Classic Bluetooth HID has no GATT HID service in its path.
        assert_eq!(parse_hid_path(r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0f20#9&1&0&0000#{x}"), None);
        // Truncated address.
        assert_eq!(parse_hid_path(r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020111_PID&183a_REV&0109_c1f8b5&Col01#x"), None);
    }
}
