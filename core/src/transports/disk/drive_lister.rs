//! Ready fixed and removable drives (copyhare-docs: core/transports/disk/drive-lister.md).

use crate::enums::devices::connection::{DeviceKind, DriveMedia};

/// Windows drive types that matter here; the rest (optical, network, RAM disk) are skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveType {
    Fixed,
    Removable,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    /// `C:\`
    pub root: String,
    pub kind: DeviceKind,
    /// Volume serial as 8 hex digits.
    pub volume_serial: String,
    pub label: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub read_only: bool,
}

/// Fixed disks are local, unless they sit on the USB bus (external disks); removable stays removable.
pub fn drive_kind(drive_type: DriveType, on_usb: bool) -> Option<DeviceKind> {
    match (drive_type, on_usb) {
        (DriveType::Fixed, false) => Some(DeviceKind::LocalDrive),
        (DriveType::Fixed, true) | (DriveType::Removable, _) => Some(DeviceKind::RemovableDrive),
        (DriveType::Other, _) => None,
    }
}

/// Every ready fixed and removable drive; one that does not answer is left out and logged.
pub fn list_drives() -> Vec<DriveInfo> {
    platform::letters()
        .into_iter()
        .filter_map(|letter| read_drive(&format!("{letter}:\\")))
        .collect()
}

/// One drive by its root (`E:\`), or `None` when it is not a ready fixed or removable drive.
pub fn read_drive(root: &str) -> Option<DriveInfo> {
    platform::read(root)
}

/// What a drive is made of, by its root (`E:\`).
pub fn read_media(root: &str) -> DriveMedia {
    platform::media(root)
}

/// The bus tells sticks and cards apart; for disks, only a spinning one loses time when it seeks.
pub fn media_of(
    drive_type: DriveType,
    on_usb: bool,
    on_card_reader: bool,
    seeks: Option<bool>,
) -> DriveMedia {
    match (drive_type, seeks) {
        _ if on_card_reader => DriveMedia::SdCard,
        (DriveType::Removable, _) if on_usb => DriveMedia::UsbStick,
        (DriveType::Fixed, Some(true)) => DriveMedia::Hdd,
        (DriveType::Fixed, Some(false)) => DriveMedia::Ssd,
        _ => DriveMedia::Unknown,
    }
}

/// The usual block size of NTFS and of Android's storage, for a place that does not tell.
pub const USUAL_BLOCK_BYTES: u64 = 4096;

/// The pieces a drive gives space in (`D:\\`).
pub fn block_size(root: &str) -> u64 {
    platform::block_size(root)
        .filter(|size| *size > 0)
        .unwrap_or(USUAL_BLOCK_BYTES)
}

#[cfg(windows)]
mod platform {
    use super::{DriveInfo, DriveType, drive_kind, media_of};
    use crate::enums::devices::connection::DriveMedia;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetDiskFreeSpaceExW, GetDiskFreeSpaceW, GetDriveTypeW, GetLogicalDrives,
        GetVolumeInformationW, OPEN_EXISTING, QueryDosDeviceW,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
        STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY,
        StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    };

    /// `FILE_READ_ONLY_VOLUME` from the volume flags.
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    pub fn letters() -> Vec<char> {
        // SAFETY: no arguments; returns a bit mask of drive letters.
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| (b'A' + i) as char)
            .filter(|letter| !leads_to_a_folder(*letter))
            .collect()
    }

    /// A letter made with `subst` answers with the name, serial, and size of the drive its folder is on: as a
    /// drive of its own it would be mistaken for that one.
    fn leads_to_a_folder(letter: char) -> bool {
        let mut target = [0u16; 1024];
        let name = wide(&format!("{letter}:"));
        // SAFETY: the name ends in NUL and the buffer's length is passed with it.
        let length =
            unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
        length > 0 && text(&target).starts_with(r"\??\")
    }

    fn drive_type(root: &[u16]) -> DriveType {
        // SAFETY: root is a NUL-terminated path.
        match unsafe { GetDriveTypeW(root.as_ptr()) } {
            DRIVE_FIXED => DriveType::Fixed,
            DRIVE_REMOVABLE => DriveType::Removable,
            _ => DriveType::Other,
        }
    }

    pub fn block_size(root: &str) -> Option<u64> {
        let root = wide(root);
        let (mut sectors, mut bytes, mut free, mut total) = (0u32, 0u32, 0u32, 0u32);
        // SAFETY: root is NUL-terminated and the out pointers are valid u32s.
        let ok = unsafe {
            GetDiskFreeSpaceW(
                root.as_ptr(),
                &mut sectors,
                &mut bytes,
                &mut free,
                &mut total,
            )
        };
        (ok != 0).then(|| u64::from(sectors) * u64::from(bytes))
    }

    pub fn media(root: &str) -> DriveMedia {
        let letter = root.trim_end_matches(['\\', ':']);
        let bus =
            ask::<STORAGE_DEVICE_DESCRIPTOR>(letter, StorageDeviceProperty).map(|d| d.BusType);
        let seeks = ask::<DEVICE_SEEK_PENALTY_DESCRIPTOR>(letter, StorageDeviceSeekPenaltyProperty)
            .map(|d| d.IncursSeekPenalty != 0);
        media_of(
            drive_type(&wide(root)),
            bus == Some(BusTypeUsb),
            matches!(bus, Some(b) if b == BusTypeSd || b == BusTypeMmc),
            seeks,
        )
    }

    pub fn read(root: &str) -> Option<DriveInfo> {
        let root_w = wide(root);
        let drive_type = drive_type(&root_w);
        if drive_type == DriveType::Other {
            return None;
        }
        let mut label = [0u16; 261];
        let mut fs = [0u16; 261];
        let mut serial = 0u32;
        let mut flags = 0u32;
        // SAFETY: buffers are sized as passed; a not-ready drive (empty card reader) returns 0.
        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                null_mut(),
                &mut flags,
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            tracing::debug!(root, "drive not ready");
            return None;
        }
        let (mut total, mut free) = (0u64, 0u64);
        // SAFETY: out pointers are valid u64s.
        if unsafe { GetDiskFreeSpaceExW(root_w.as_ptr(), &mut free, &mut total, null_mut()) } == 0 {
            tracing::warn!(root, "drive size unreadable");
            return None;
        }
        let letter = root.trim_end_matches(['\\', ':']);
        Some(DriveInfo {
            root: root.to_string(),
            kind: drive_kind(
                drive_type,
                drive_type == DriveType::Fixed && is_on_usb(letter),
            )?,
            volume_serial: format!("{serial:08X}"),
            label: text(&label),
            file_system: text(&fs),
            total_bytes: total,
            free_bytes: free,
            read_only: flags & FILE_READ_ONLY_VOLUME != 0,
        })
    }

    fn is_on_usb(letter: &str) -> bool {
        ask::<STORAGE_DEVICE_DESCRIPTOR>(letter, StorageDeviceProperty)
            .is_some_and(|d| d.BusType == BusTypeUsb)
    }

    /// Asks the volume's disk for one property; opening with no access rights needs no admin. `T` must be the
    /// plain C struct Windows documents for `property`.
    fn ask<T: Default>(letter: &str, property: STORAGE_PROPERTY_ID) -> Option<T> {
        let path = wide(&format!("\\\\.\\{letter}:"));
        // SAFETY: path is NUL-terminated; the handle is closed below.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: property,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut descriptor = T::default();
        let mut returned = 0u32;
        // SAFETY: input and output buffers are valid for their stated sizes.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                (&query as *const STORAGE_PROPERTY_QUERY).cast(),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                (&raw mut descriptor).cast(),
                size_of::<T>() as u32,
                &mut returned,
                null_mut(),
            )
        };
        // SAFETY: handle came from CreateFileW above.
        unsafe { CloseHandle(handle) };
        (ok != 0).then_some(descriptor)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::DriveInfo;
    use crate::enums::devices::connection::DriveMedia;

    pub fn media(_root: &str) -> DriveMedia {
        DriveMedia::Unknown
    }

    pub fn letters() -> Vec<char> {
        Vec::new()
    }

    pub fn read(_root: &str) -> Option<DriveInfo> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_drives_by_type_and_bus() {
        assert_eq!(
            drive_kind(DriveType::Fixed, false),
            Some(DeviceKind::LocalDrive)
        );
        assert_eq!(
            drive_kind(DriveType::Fixed, true),
            Some(DeviceKind::RemovableDrive)
        );
        assert_eq!(
            drive_kind(DriveType::Removable, false),
            Some(DeviceKind::RemovableDrive)
        );
        assert_eq!(drive_kind(DriveType::Other, false), None);
    }

    #[test]
    fn tells_disks_sticks_and_cards_apart() {
        use DriveType::{Fixed, Removable};
        assert_eq!(media_of(Fixed, false, false, Some(false)), DriveMedia::Ssd);
        assert_eq!(media_of(Fixed, true, false, Some(true)), DriveMedia::Hdd);
        assert_eq!(media_of(Fixed, false, false, None), DriveMedia::Unknown);
        assert_eq!(media_of(Removable, true, false, None), DriveMedia::UsbStick);
        assert_eq!(media_of(Removable, false, true, None), DriveMedia::SdCard);
        assert_eq!(media_of(Removable, false, false, None), DriveMedia::Unknown);
    }

    #[cfg(windows)]
    #[test]
    fn lists_the_system_drive() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let drive = read_drive(&format!("{system}\\")).expect("the system drive is ready");
        assert_eq!(drive.kind, DeviceKind::LocalDrive);
        assert!(drive.total_bytes >= drive.free_bytes && drive.total_bytes > 0);
        assert_eq!(drive.volume_serial.len(), 8);
        assert!(block_size(&drive.root).is_power_of_two());
        assert!(list_drives().iter().any(|d| d.root == drive.root));
    }
}
