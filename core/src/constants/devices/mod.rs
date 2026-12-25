//! ADB and device-watch limits (copyhare-docs: core/constants/devices/adb-constants.md).

use std::time::Duration;

pub const PLATFORM_TOOLS_URL: &str =
    "https://dl.google.com/android/repository/platform-tools-latest-windows.zip";
/// Files a platform-tools download must hold under `platform-tools/`.
pub const PLATFORM_TOOLS_FILES: &[&str] = &["adb.exe", "AdbWinApi.dll", "AdbWinUsbApi.dll"];
pub const ADB_POLL_INTERVAL: Duration = Duration::from_secs(2);
pub const DEVICE_GONE_AFTER_POLLS: u32 = 2;
pub const ADB_SERVER_PORT: u16 = 5037;
pub const ADB_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// For device commands that can run long without output, such as deleting a big folder.
pub const ADB_LONG_COMMAND_TIMEOUT: Duration = Duration::from_secs(60 * 60);
pub const ADB_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
pub const EMULATOR_SERIAL_PREFIX: &str = "emulator-";
pub const EMULATOR_PROPERTIES: &[&str] = &["ro.kernel.qemu", "ro.boot.qemu"];
pub const GOOGLE_USB_DRIVER_URL: &str = "https://developer.android.com/studio/run/win-usb";
pub const NICKNAME_MAX_LENGTH: usize = 40;
pub const LAST_DESTINATIONS_KEPT: usize = 5;
/// `lastSeenAt` is written at most this often per device, so polling does not write every 2 s.
pub const LAST_SEEN_WRITE_SECS: i64 = 60;
/// Prefix of a drive's serial, so a volume serial never equals an ADB serial.
pub const DRIVE_SERIAL_PREFIX: &str = "volume:";
