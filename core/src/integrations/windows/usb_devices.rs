//! Android devices Windows sees on USB: the composite device and its MTP and ADB interfaces.
//! Read with the configuration manager, then sorted by plain functions that tests cover.

/// One present USB device node and the properties the device watch needs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UsbNode {
    /// `USB\VID_18D1&PID_4EE2\SERIAL01` or an interface `USB\VID_18D1&PID_4EE2&MI_01\6&...`.
    pub instance_id: String,
    pub parent: Option<String>,
    pub compatible_ids: Vec<String>,
    pub location_paths: Vec<String>,
    pub friendly_name: Option<String>,
    /// 0 when the driver works; 28 means no driver installed.
    pub problem_code: u32,
    /// The port number on the parent hub.
    pub address: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbInterface {
    Missing,
    Ready,
    DriverMissing,
}

/// An Android device on USB, whether or not ADB lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbAndroid {
    /// The USB serial, which ADB also uses (compare without case).
    pub serial: String,
    pub name: Option<String>,
    pub adb: AdbInterface,
    pub has_mtp: bool,
    pub location_paths: Vec<String>,
    /// The hub the device is plugged into, and the port, for asking the link speed.
    pub hub: Option<String>,
    pub port: Option<u32>,
}

const ADB_CLASS: &str = "class_ff&subclass_42&prot_01";
const MTP_IDS: &[&str] = &["usb\\ms_comp_mtp"];

fn has_id(node: &UsbNode, needle: &str) -> bool {
    node.compatible_ids
        .iter()
        .any(|id| id.to_lowercase().contains(needle))
}

fn is_interface(instance_id: &str) -> bool {
    instance_id.to_uppercase().contains("&MI_")
}

/// The last part of the instance id, when it is a real serial (Windows makes up ids with `&`).
fn serial_of(instance_id: &str) -> Option<String> {
    let last = instance_id.rsplit('\\').next()?;
    (!last.is_empty() && !last.contains('&')).then(|| last.to_string())
}

/// Groups interfaces under their device and keeps devices with an ADB or MTP interface.
pub fn classify(nodes: &[UsbNode]) -> Vec<UsbAndroid> {
    let mut found: Vec<UsbAndroid> = Vec::new();
    for device in nodes.iter().filter(|n| !is_interface(&n.instance_id)) {
        let Some(serial) = serial_of(&device.instance_id) else {
            continue;
        };
        let children: Vec<&UsbNode> = nodes
            .iter()
            .filter(|n| {
                is_interface(&n.instance_id)
                    && n.parent
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&device.instance_id))
            })
            .collect();
        // A single-interface device (recovery, sideload) carries the ADB class itself.
        let parts: Vec<&UsbNode> = if children.is_empty() {
            vec![device]
        } else {
            children
        };
        let adb_node = parts.iter().find(|n| has_id(n, ADB_CLASS));
        let mtp_node = parts
            .iter()
            .find(|n| MTP_IDS.iter().any(|id| has_id(n, id)));
        if adb_node.is_none() && mtp_node.is_none() {
            continue;
        }
        let adb = match adb_node {
            None => AdbInterface::Missing,
            Some(n) if n.problem_code != 0 => AdbInterface::DriverMissing,
            Some(_) => AdbInterface::Ready,
        };
        let hub = device.parent.clone();
        found.push(UsbAndroid {
            serial,
            name: mtp_node.and_then(|n| n.friendly_name.clone()),
            adb,
            has_mtp: mtp_node.is_some(),
            location_paths: device.location_paths.clone(),
            hub,
            port: device.address,
        });
    }
    found
}

/// Android devices present on USB right now; empty off Windows or when Windows refuses.
pub fn list_usb_androids() -> Vec<UsbAndroid> {
    classify(&platform::usb_nodes())
}

#[cfg(windows)]
pub(crate) mod platform {
    use super::UsbNode;
    use std::ptr::null_mut;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
        CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
        CM_Locate_DevNodeW, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::Properties::{
        DEVPKEY_Device_Address, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_FriendlyName,
        DEVPKEY_Device_LocationPaths, DEVPKEY_Device_Parent, DEVPKEY_Device_ProblemCode,
    };
    use windows_sys::Win32::Foundation::DEVPROPKEY;

    pub(crate) fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Splits a NUL-separated, double-NUL-ended list.
    pub(crate) fn multi(buffer: &[u16]) -> Vec<String> {
        buffer
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    pub fn usb_nodes() -> Vec<UsbNode> {
        let filter = wide("USB");
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut size = 0u32;
        // SAFETY: filter is NUL-terminated; size receives the buffer length in characters.
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, filter.as_ptr(), flags) } != CR_SUCCESS {
            return Vec::new();
        }
        let mut ids = vec![0u16; size as usize];
        // SAFETY: ids holds `size` characters.
        if unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), ids.as_mut_ptr(), size, flags) }
            != CR_SUCCESS
        {
            return Vec::new();
        }
        multi(&ids).into_iter().filter_map(|id| node(&id)).collect()
    }

    pub(crate) fn locate(instance_id: &str) -> Option<u32> {
        let id = wide(instance_id);
        let mut devinst = 0u32;
        // SAFETY: id is NUL-terminated; devinst receives the handle.
        let result =
            unsafe { CM_Locate_DevNodeW(&mut devinst, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        (result == CR_SUCCESS).then_some(devinst)
    }

    fn node(instance_id: &str) -> Option<UsbNode> {
        let devinst = locate(instance_id)?;
        Some(UsbNode {
            instance_id: instance_id.to_string(),
            parent: strings(devinst, &DEVPKEY_Device_Parent).into_iter().next(),
            compatible_ids: strings(devinst, &DEVPKEY_Device_CompatibleIds),
            location_paths: strings(devinst, &DEVPKEY_Device_LocationPaths),
            friendly_name: strings(devinst, &DEVPKEY_Device_FriendlyName)
                .into_iter()
                .next(),
            problem_code: number(devinst, &DEVPKEY_Device_ProblemCode).unwrap_or(0),
            address: number(devinst, &DEVPKEY_Device_Address),
        })
    }

    fn raw(devinst: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
        let mut kind = 0u32;
        let mut size = 0u32;
        // SAFETY: a size query with a null buffer.
        unsafe { CM_Get_DevNode_PropertyW(devinst, key, &mut kind, null_mut(), &mut size, 0) };
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        // SAFETY: `buffer` has the `size` bytes the query asked for.
        let result = unsafe {
            CM_Get_DevNode_PropertyW(devinst, key, &mut kind, buffer.as_mut_ptr(), &mut size, 0)
        };
        (result == CR_SUCCESS).then_some(buffer)
    }

    fn strings(devinst: u32, key: &DEVPROPKEY) -> Vec<String> {
        raw(devinst, key).map_or_else(Vec::new, |bytes| {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            multi(&units)
        })
    }

    fn number(devinst: u32, key: &DEVPROPKEY) -> Option<u32> {
        raw(devinst, key)
            .filter(|b| b.len() >= 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[cfg(not(windows))]
pub(crate) mod platform {
    pub fn usb_nodes() -> Vec<super::UsbNode> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: &str, compat: &[&str], problem: u32) -> UsbNode {
        UsbNode {
            instance_id: id.into(),
            parent: Some(parent.into()),
            compatible_ids: compat.iter().map(|s| s.to_string()).collect(),
            location_paths: vec![],
            friendly_name: None,
            problem_code: problem,
            address: Some(5),
        }
    }

    /// The AYN Thor as Windows reported it: composite device, MTP interface 00, ADB interface 01.
    fn thor(adb_problem: u32) -> Vec<UsbNode> {
        let mut device = node(
            "USB\\VID_18D1&PID_4EE2\\SERIAL01",
            "USB\\ROOT_HUB30\\4&23a75023&0&0",
            &["USB\\COMPOSITE"],
            0,
        );
        device.location_paths =
            vec!["ACPI(_SB_)#ACPI(PC00)#ACPI(XHCI)#ACPI(RHUB)#ACPI(HS05)".into()];
        let mut mtp = node(
            "USB\\VID_18D1&PID_4EE2&MI_00\\6&6CCFD46&0&0000",
            "USB\\VID_18D1&PID_4EE2\\SERIAL01",
            &["USB\\MS_COMP_MTP", "USB\\Class_06&SubClass_01&Prot_01"],
            0,
        );
        mtp.friendly_name = Some("AYN Thor".into());
        let adb = node(
            "USB\\VID_18D1&PID_4EE2&MI_01\\6&6CCFD46&0&0001",
            "USB\\VID_18D1&PID_4EE2\\SERIAL01",
            &["USB\\MS_COMP_WINUSB", "USB\\Class_ff&SubClass_42&Prot_01"],
            adb_problem,
        );
        vec![device, mtp, adb]
    }

    #[test]
    fn finds_the_thor_with_its_interfaces() {
        let found = classify(&thor(0));
        assert_eq!(found.len(), 1);
        let thor = &found[0];
        assert_eq!(thor.serial, "SERIAL01");
        assert_eq!(thor.name.as_deref(), Some("AYN Thor"));
        assert_eq!((thor.adb, thor.has_mtp), (AdbInterface::Ready, true));
        assert_eq!(thor.hub.as_deref(), Some("USB\\ROOT_HUB30\\4&23a75023&0&0"));
        assert_eq!(thor.port, Some(5));
    }

    #[test]
    fn reports_a_missing_adb_driver_and_mtp_only_devices() {
        assert_eq!(classify(&thor(28))[0].adb, AdbInterface::DriverMissing);
        let mtp_only: Vec<UsbNode> = thor(0).into_iter().take(2).collect();
        assert_eq!(classify(&mtp_only)[0].adb, AdbInterface::Missing);
    }

    #[test]
    fn ignores_other_usb_devices_and_made_up_serials() {
        let keyboard = vec![
            node(
                "USB\\VID_046D&PID_C31C\\5&4D3E004&0&8",
                "USB\\ROOT_HUB30\\x",
                &["USB\\COMPOSITE"],
                0,
            ),
            node(
                "USB\\VID_046D&PID_C31C&MI_00\\6&1&0&0000",
                "USB\\VID_046D&PID_C31C\\5&4D3E004&0&8",
                &["USB\\Class_03"],
                0,
            ),
        ];
        assert!(classify(&keyboard).is_empty());
        // A PTP camera shares the still-image class with MTP but has no MTP descriptor.
        let camera = vec![node(
            "USB\\VID_04A9&PID_1234\\CAM123",
            "USB\\ROOT_HUB30\\x",
            &["USB\\Class_06&SubClass_01&Prot_01"],
            0,
        )];
        assert!(classify(&camera).is_empty());
    }

    #[test]
    fn a_single_interface_adb_device_counts() {
        let sideload = vec![node(
            "USB\\VID_18D1&PID_D001\\SERIAL01",
            "USB\\ROOT_HUB30\\x",
            &["USB\\Class_ff&SubClass_42&Prot_01"],
            0,
        )];
        assert_eq!(classify(&sideload)[0].adb, AdbInterface::Ready);
    }
}
