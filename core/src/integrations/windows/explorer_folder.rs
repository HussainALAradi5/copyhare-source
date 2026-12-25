//! Which device folder an Explorer window shows, and its path on the device
//! (copyhare-docs: core/integrations/windows/explorer-paste.md).

use super::usb_devices::UsbNode;
use crate::models::devices::StorageRoot;

/// The first storage of every Android device over MTP: its internal storage.
const PRIMARY_STORAGE: &str = "10001";
const PRIMARY_PATH: &str = "/sdcard";
/// Android and Windows count a card's size a little differently.
const SIZE_TOLERANCE: f64 = 0.05;

/// A storage as Explorer writes it in a folder's path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageRef {
    pub id: String,
    pub capacity: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerFolder {
    pub serial: String,
    pub storage: StorageRef,
    /// Device, storage, then every folder, as Explorer shows them.
    pub names: Vec<String>,
}

impl ExplorerFolder {
    pub fn folders(&self) -> &[String] {
        self.names.get(2..).unwrap_or_default()
    }

    /// `AYN Thor\Internal shared storage\Library`, as the Windows copy window writes it.
    pub fn display_path(&self) -> String {
        self.names.join("\\")
    }
}

/// The parts of a portable device's folder path.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ShellPath {
    /// `USB\VID_18D1&PID_4EE2&MI_00\6&6CCFD46&0&0000`
    pub instance_id: String,
    pub storage: StorageRef,
    /// Folders below the storage.
    pub depth: usize,
}

/// Reads `...\\?\usb#vid_..#id#{class}\SID-{10001,,capacity}\{folder}...`. The device itself (no storage) and
/// every other folder give nothing.
pub(super) fn parse_shell_path(path: &str) -> Option<ShellPath> {
    let start = path.find("\\\\?\\")? + 4;
    let (interface, rest) = path[start..].split_once("\\SID-{")?;
    if !interface.get(..4)?.eq_ignore_ascii_case("usb#") {
        return None;
    }
    let instance = interface.split_once("#{").map_or(interface, |(id, _)| id);
    let (storage, folders) = rest.split_once('}')?;
    let mut parts = storage.split(',');
    Some(ShellPath {
        instance_id: instance.replace('#', "\\").to_uppercase(),
        storage: StorageRef {
            id: parts.next()?.to_string(),
            capacity: parts.next_back().and_then(|size| size.parse().ok()),
        },
        depth: folders.matches("\\{").count(),
    })
}

/// The serial of the device an MTP interface belongs to; made-up ids (with `&`) are not serials.
pub(super) fn serial_of_interface(nodes: &[UsbNode], instance_id: &str) -> Option<String> {
    let device = if instance_id.to_uppercase().contains("&MI_") {
        nodes
            .iter()
            .find(|n| n.instance_id.eq_ignore_ascii_case(instance_id))?
            .parent
            .clone()?
    } else {
        instance_id.to_string()
    };
    let serial = device.rsplit('\\').next()?;
    (!serial.is_empty() && !serial.contains('&')).then(|| serial.to_string())
}

/// The folder's path on the device; nothing when the storage does not match exactly one root.
pub fn to_device_path(
    storage: &StorageRef,
    folders: &[String],
    roots: &[StorageRoot],
) -> Option<String> {
    let root = if storage.id == PRIMARY_STORAGE {
        PRIMARY_PATH
    } else {
        let capacity = storage.capacity? as f64;
        let mut matching = roots.iter().filter(|r| {
            r.path != PRIMARY_PATH
                && (r.total_bytes as f64 - capacity).abs() <= capacity * SIZE_TOLERANCE
        });
        let only = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        &only.path
    };
    if folders.iter().any(|f| f.contains('/') || f == "..") {
        return None;
    }
    Some(
        std::iter::once(root.trim_end_matches('/'))
            .chain(folders.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("/"),
    )
}

#[cfg(windows)]
pub(super) mod platform {
    use super::{ExplorerFolder, ShellPath, parse_shell_path, serial_of_interface};
    use crate::integrations::windows::device_files::{DeviceFiles, DeviceFolder};
    use crate::integrations::windows::usb_devices::platform::usb_nodes;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Storage::EnhancedStorage::PKEY_FileName;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IServiceProvider,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        IFolderView, IPersistFolder2, IShellBrowser, IShellItem, IShellItem2, IShellItemArray,
        IShellWindows, SHCreateItemFromIDList, SID_STopLevelBrowser, SIGDN,
        SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_SELECTION,
        ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GA_ROOT, GetAncestor};
    use windows::core::{Interface, Result, w};

    /// One Explorer tab.
    pub struct ExplorerTab {
        /// The window the tab is in.
        pub window: HWND,
        tab: HWND,
        view: IFolderView,
    }

    /// Every open Explorer tab. Needs COM on this thread.
    pub fn open_tabs() -> Vec<ExplorerTab> {
        // SAFETY: plain COM calls; every interface is released by its wrapper.
        let windows: Result<IShellWindows> =
            unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) };
        let Ok(windows) = windows else {
            return Vec::new();
        };
        // SAFETY: as above.
        let count = unsafe { windows.Count() }.unwrap_or(0);
        (0..count)
            .filter_map(|index| tab(&windows, index).ok())
            .collect()
    }

    fn tab(windows: &IShellWindows, index: i32) -> Result<ExplorerTab> {
        // SAFETY: as above.
        unsafe {
            let services: IServiceProvider = windows.Item(&VARIANT::from(index))?.cast()?;
            let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
            let tab = browser.GetWindow()?;
            Ok(ExplorerTab {
                window: GetAncestor(tab, GA_ROOT),
                tab,
                view: browser.QueryActiveShellView()?.cast()?,
            })
        }
    }

    impl ExplorerTab {
        /// The tab in front is the first tab window of its Explorer window.
        pub fn is_in_front(&self) -> bool {
            // SAFETY: reads window relations only.
            let first =
                unsafe { FindWindowExW(Some(self.window), None, w!("ShellTabWindowClass"), None) };
            first.map_or(true, |first| first == self.tab)
        }

        fn item(&self) -> Result<IShellItem> {
            // SAFETY: the id list is freed once the item holds its own copy.
            unsafe {
                let folder: IPersistFolder2 = self.view.GetFolder()?;
                let id_list = folder.GetCurFolder()?;
                let item = SHCreateItemFromIDList(id_list);
                CoTaskMemFree(Some(id_list.cast_const().cast()));
                item
            }
        }

        /// Explorer's own path of the folder, to notice a change cheaply.
        pub fn shell_path(&self) -> Option<String> {
            name(&self.item().ok()?, SIGDN_DESKTOPABSOLUTEPARSING)
        }

        /// The device folder it shows; nothing for any other folder.
        pub fn device_folder(&self) -> Option<ExplorerFolder> {
            device_folder_of(self.item().ok()?)
        }

        /// The PC folder it shows; nothing for a device or a view such as Home.
        pub fn pc_folder(&self) -> Option<String> {
            name(&self.item().ok()?, SIGDN_FILESYSPATH)
        }

        /// Selected files and folders that are on a device.
        pub fn selected_device_files(&self) -> Option<DeviceFiles> {
            // SAFETY: a COM call.
            device_items(&unsafe { self.view.Items::<IShellItemArray>(SVGIO_SELECTION) }.ok()?)
        }

        /// Selected files and folders that are on the PC.
        pub fn selected_files(&self) -> Vec<String> {
            // SAFETY: plain COM calls.
            unsafe {
                let Ok(items) = self.view.Items::<IShellItemArray>(SVGIO_SELECTION) else {
                    return Vec::new();
                };
                (0..items.GetCount().unwrap_or(0))
                    .filter_map(|i| name(&items.GetItemAt(i).ok()?, SIGDN_FILESYSPATH))
                    .collect()
            }
        }
    }

    fn device_folder_of(mut item: IShellItem) -> Option<ExplorerFolder> {
        let ShellPath {
            instance_id,
            storage,
            depth,
        } = parse_shell_path(&name(&item, SIGDN_DESKTOPABSOLUTEPARSING)?)?;
        let serial = serial_of_interface(&usb_nodes(), &instance_id)?;
        let mut names = vec![name(&item, SIGDN_NORMALDISPLAY)?];
        // Up to the storage, then the device.
        for _ in 0..=depth {
            // SAFETY: a COM call.
            item = unsafe { item.GetParent() }.ok()?;
            names.insert(0, name(&item, SIGDN_NORMALDISPLAY)?);
        }
        Some(ExplorerFolder {
            serial,
            storage,
            names,
        })
    }

    /// The items when all of them sit in one folder of one device; a whole storage is not taken.
    pub fn device_items(items: &IShellItemArray) -> Option<DeviceFiles> {
        // SAFETY: plain COM calls.
        unsafe {
            let count = items.GetCount().ok().filter(|count| *count > 0)?;
            let first = items.GetItemAt(0).ok()?;
            let parent_of = |item: &IShellItem| {
                let path = name(item, SIGDN_DESKTOPABSOLUTEPARSING)?;
                (parse_shell_path(&path)?.depth > 0).then_some(())?;
                Some(path.rsplit_once("\\{")?.0.to_string())
            };
            let parent = parent_of(&first)?;
            let names = (0..count)
                .map(|index| {
                    let item = items.GetItemAt(index).ok()?;
                    (parent_of(&item)? == parent).then(|| full_name(&item))?
                })
                .collect::<Option<Vec<_>>>()?;
            let folder = device_folder_of(first.GetParent().ok()?)?;
            Some(DeviceFiles {
                folder: DeviceFolder::Explorer {
                    folders: folder.folders().to_vec(),
                    storage: folder.storage,
                },
                serial: folder.serial,
                names,
                cut: false,
            })
        }
    }

    /// The name with its extension, which Explorer may hide. Folders have no such property.
    fn full_name(item: &IShellItem) -> Option<String> {
        // SAFETY: the returned text is freed after it is copied.
        unsafe {
            let found = item
                .cast::<IShellItem2>()
                .and_then(|item| item.GetString(&PKEY_FileName));
            let Ok(text) = found else {
                return name(item, SIGDN_NORMALDISPLAY);
            };
            let name = text.to_string().ok();
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            name
        }
    }

    fn name(item: &IShellItem, kind: SIGDN) -> Option<String> {
        // SAFETY: the returned text is freed after it is copied.
        unsafe {
            let text = item.GetDisplayName(kind).ok()?;
            let name = text.to_string().ok();
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THOR: &str = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_18d1&pid_4ee2&mi_00#6&6ccfd46&0&0000#{6ac27878-a6fa-4155-ba85-f98f491d4f33}\SID-{10001,,1002629873664}\{66D2909A-0000-0000-0000-000000000000}";

    fn root(path: &str, total_bytes: u64) -> StorageRoot {
        StorageRoot {
            path: path.into(),
            label: String::new(),
            total_bytes,
            free_bytes: 0,
            is_removable: path != PRIMARY_PATH,
            is_restricted: false,
            file_system: None,
        }
    }

    #[test]
    fn reads_the_thors_folder_as_explorer_wrote_it() {
        let path = parse_shell_path(THOR).unwrap();
        assert_eq!(
            path.instance_id,
            "USB\\VID_18D1&PID_4EE2&MI_00\\6&6CCFD46&0&0000"
        );
        assert_eq!(path.storage.id, "10001");
        assert_eq!(path.storage.capacity, Some(1_002_629_873_664));
        assert_eq!(path.depth, 1);
    }

    #[test]
    fn other_folders_are_not_device_folders() {
        for path in [
            "D:\\games",
            "\\\\?\\D:\\games",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            // The device itself: files cannot be pasted beside its storages.
            THOR.split("\\SID-").next().unwrap(),
        ] {
            assert_eq!(parse_shell_path(path), None, "{path}");
        }
    }

    #[test]
    fn the_interfaces_parent_holds_the_serial() {
        let interface = "USB\\VID_18D1&PID_4EE2&MI_00\\6&6CCFD46&0&0000";
        let nodes = [UsbNode {
            instance_id: interface.to_lowercase(),
            parent: Some("USB\\VID_18D1&PID_4EE2\\SERIAL01".into()),
            ..UsbNode::default()
        }];
        assert_eq!(
            serial_of_interface(&nodes, interface).as_deref(),
            Some("SERIAL01")
        );
        assert_eq!(serial_of_interface(&[], interface), None);
        assert_eq!(
            serial_of_interface(&[], "USB\\VID_04E8&PID_6860\\R5CT").as_deref(),
            Some("R5CT")
        );
        assert_eq!(serial_of_interface(&[], "USB\\VID_1&PID_2\\5&1&0&8"), None);
    }

    #[test]
    fn maps_storages_to_paths_and_never_guesses() {
        let folders = ["Library".to_string(), "old games".to_string()];
        let internal = StorageRef {
            id: "10001".into(),
            capacity: None,
        };
        assert_eq!(
            to_device_path(&internal, &folders, &[]).as_deref(),
            Some("/sdcard/Library/old games")
        );
        let card = StorageRef {
            id: "20001".into(),
            capacity: Some(512_000_000_000),
        };
        let one = [
            root("/sdcard", 512_000_000_000),
            root("/storage/1234-ABCD", 511_000_000_000),
        ];
        assert_eq!(
            to_device_path(&card, &folders, &one).as_deref(),
            Some("/storage/1234-ABCD/Library/old games")
        );
        let two = [
            root("/storage/1234-ABCD", 512_000_000_000),
            root("/storage/5678-ABCD", 512_000_000_000),
        ];
        assert_eq!(to_device_path(&card, &folders, &two), None);
        assert_eq!(to_device_path(&card, &folders, &[]), None);
        assert_eq!(to_device_path(&internal, &["..".to_string()], &[]), None);
    }
}
