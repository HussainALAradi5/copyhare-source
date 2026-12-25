//! The USB mode a device runs at (copyhare-docs: core/integrations/windows/usb-link-speed.md).
//! First asks the hub the device is plugged into; when the hub does not answer, reads the root
//! port from the location path (`ACPI(HS05)` is a USB 2.0 port, `ACPI(SS01)` a USB 3 port).

use super::usb_devices::UsbAndroid;
use crate::enums::devices::connection::LinkSpeed;

pub fn link_speed(device: &UsbAndroid) -> LinkSpeed {
    let from_hub = match (&device.hub, device.port) {
        (Some(hub), Some(port)) => platform::ask_hub(hub, port),
        _ => None,
    };
    from_hub
        .or_else(|| speed_from_location_paths(&device.location_paths))
        .unwrap_or(LinkSpeed::Unknown)
}

/// Reads the root hub port kind from paths such as `ACPI(_SB_)#ACPI(PC00)#ACPI(XHCI)#ACPI(RHUB)#ACPI(HS05)`.
pub fn speed_from_location_paths(paths: &[String]) -> Option<LinkSpeed> {
    paths.iter().find_map(|path| {
        path.split('#').find_map(|part| {
            let port = part
                .strip_prefix("ACPI(")?
                .strip_suffix(')')?
                .to_uppercase();
            let digits =
                |rest: &str| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric());
            if port.starts_with("HS") && digits(&port[2..]) {
                Some(LinkSpeed::Usb2HighSpeed)
            } else if port.starts_with("SS") && digits(&port[2..]) {
                Some(LinkSpeed::Usb3SuperSpeed)
            } else {
                None
            }
        })
    })
}

/// Reads the hub's answer flags (`USB_NODE_CONNECTION_INFORMATION_EX_V2`).
fn speed_from_flags(flags: u32) -> LinkSpeed {
    const SUPER_SPEED: u32 = 1 << 0;
    const SUPER_SPEED_PLUS: u32 = 1 << 2;
    if flags & SUPER_SPEED_PLUS != 0 {
        LinkSpeed::Usb3SuperSpeedPlus
    } else if flags & SUPER_SPEED != 0 {
        LinkSpeed::Usb3SuperSpeed
    } else {
        LinkSpeed::Usb2HighSpeed
    }
}

#[cfg(windows)]
mod platform {
    use super::speed_from_flags;
    use crate::enums::devices::connection::LinkSpeed;
    use crate::integrations::windows::usb_devices::platform::{multi, wide};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::Usb::{
        GUID_DEVINTERFACE_USB_HUB, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    /// The four `u32`s of `USB_NODE_CONNECTION_INFORMATION_EX_V2`.
    #[repr(C)]
    struct ConnectionInfoV2 {
        connection_index: u32,
        length: u32,
        supported_protocols: u32,
        flags: u32,
    }

    const ASK_USB_1_2_3: u32 = 0b111;

    pub fn ask_hub(hub_instance_id: &str, port: u32) -> Option<LinkSpeed> {
        let path = hub_path(hub_instance_id)?;
        let path_w = wide(&path);
        // SAFETY: path_w is NUL-terminated; the handle is closed below.
        let handle = unsafe {
            CreateFileW(
                path_w.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut info = ConnectionInfoV2 {
            connection_index: port,
            length: size_of::<ConnectionInfoV2>() as u32,
            supported_protocols: ASK_USB_1_2_3,
            flags: 0,
        };
        let mut returned = 0u32;
        let size = size_of::<ConnectionInfoV2>() as u32;
        let pointer = (&mut info as *mut ConnectionInfoV2).cast();
        // SAFETY: the same buffer is the input and the output, both `size` bytes.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2,
                pointer,
                size,
                pointer,
                size,
                &mut returned,
                null_mut(),
            )
        };
        // SAFETY: handle came from CreateFileW above.
        unsafe { CloseHandle(handle) };
        (ok != 0).then(|| speed_from_flags(info.flags))
    }

    fn hub_path(hub_instance_id: &str) -> Option<String> {
        let id = wide(hub_instance_id);
        let mut size = 0u32;
        // SAFETY: id is NUL-terminated; size receives the length in characters.
        let result = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut size,
                &GUID_DEVINTERFACE_USB_HUB,
                id.as_ptr(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if result != CR_SUCCESS || size <= 1 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize];
        // SAFETY: buffer holds `size` characters.
        let result = unsafe {
            CM_Get_Device_Interface_ListW(
                &GUID_DEVINTERFACE_USB_HUB,
                id.as_ptr(),
                buffer.as_mut_ptr(),
                size,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        (result == CR_SUCCESS)
            .then(|| multi(&buffer).into_iter().next())
            .flatten()
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn ask_hub(_hub: &str, _port: u32) -> Option<crate::enums::devices::connection::LinkSpeed> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_the_root_port_kind() {
        // The Thor as Windows reported it.
        let thor = paths(&[
            "PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(5)",
            "ACPI(_SB_)#ACPI(PC00)#ACPI(XHCI)#ACPI(RHUB)#ACPI(HS05)",
        ]);
        assert_eq!(
            speed_from_location_paths(&thor),
            Some(LinkSpeed::Usb2HighSpeed)
        );
        let usb3 = paths(&["ACPI(_SB_)#ACPI(PCI0)#ACPI(XHC_)#ACPI(RHUB)#ACPI(SS01)"]);
        assert_eq!(
            speed_from_location_paths(&usb3),
            Some(LinkSpeed::Usb3SuperSpeed)
        );
        assert_eq!(
            speed_from_location_paths(&paths(&["PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(5)"])),
            None
        );
    }

    #[test]
    fn reads_the_hub_flags() {
        assert_eq!(speed_from_flags(0), LinkSpeed::Usb2HighSpeed);
        assert_eq!(speed_from_flags(0b0011), LinkSpeed::Usb3SuperSpeed);
        assert_eq!(speed_from_flags(0b1111), LinkSpeed::Usb3SuperSpeedPlus);
    }
}
