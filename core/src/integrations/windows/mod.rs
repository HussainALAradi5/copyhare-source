//! What only Windows can tell: Android devices seen over USB (even without ADB) and their link speed.

mod clipboard;
#[cfg(windows)]
mod copy_window_watch;
#[cfg(windows)]
mod copy_windows;
mod device_files;
#[cfg(windows)]
mod explorer_asker;
mod explorer_folder;
mod explorer_menu;
mod explorer_paste;
mod message;
mod paste_rules;
pub mod power;
mod startup;
mod usb_devices;
mod usb_link_speed;

pub use clipboard::{ClipboardFiles, has_files, read_file_list, write_file_list};
pub use device_files::{
    DeviceFiles, DeviceFolder, has_device_files, read_device_files, write_device_files,
};
pub use explorer_folder::{ExplorerFolder, StorageRef, to_device_path};
pub use explorer_menu::{is_menu_registered, register_menu, unregister_menu};
pub use explorer_paste::{ExplorerWatch, PasteHandler, PasteRequest, PasteRoute};
pub use message::show_message;
pub use paste_rules::{is_in, pastes_on_pc};
pub use startup::set_start_with_windows;
pub use usb_devices::{AdbInterface, UsbAndroid, UsbNode, classify, list_usb_androids};
pub use usb_link_speed::{link_speed, speed_from_location_paths};
