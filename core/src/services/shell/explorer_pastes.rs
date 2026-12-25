//! The clipboard, and the pastes the Explorer watch hands over
//! (copyhare-docs: core/services/shell/shell.md, core/integrations/windows/explorer-paste.md).

use super::shell_service::{ShellService, existing, pc_locations};
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::dtos::shell::PasteDto;
use crate::engines::transfers::verifier::chunked;
use crate::enums::transfers::ConflictPolicy;
use crate::errors::{AppError, AppResult, codes};
use crate::integrations::windows::{
    DeviceFiles, DeviceFolder, PasteHandler, PasteRequest, PasteRoute, is_in, pastes_on_pc,
    read_device_files, read_file_list, to_device_path, write_device_files, write_file_list,
};
use crate::models::devices::Device;
use crate::transports::disk::can_add_to;
use crate::utilities::common::paths::quote_for_device_shell;
use std::path::Path;
use std::sync::Weak;
use uuid::Uuid;

fn source_unavailable() -> AppError {
    AppError::new(
        codes::CLIPBOARD_SOURCE_UNAVAILABLE,
        "The device the files were copied from is not ready",
    )
}

fn in_folder(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

impl ShellService {
    /// Ctrl+V inside CopyHare: the files Explorer or CopyHare copied go to `target`.
    pub fn paste_from_clipboard(&self, target: LocationDto) -> AppResult<PasteDto> {
        if let Some(files) = read_device_files()? {
            let (device, folder) = self.origin_of(&files).ok_or_else(source_unavailable)?;
            let sources = on_device(&device, &folder, &files.names);
            return self.begin_paste(sources, target, files.cut, None);
        }
        let files = read_file_list()?;
        let sources = existing(files.paths);
        if sources.is_empty() {
            return Err(AppError::new(
                codes::CLIPBOARD_EMPTY,
                "The clipboard holds no files",
            ));
        }
        self.begin_paste(pc_locations(sources), target, files.cut, None)
    }

    /// Ctrl+C in CopyHare. Explorer can paste files of this PC; files of a device go on CopyHare's own
    /// list, which it pastes itself.
    pub fn copy_to_clipboard(&self, sources: &[LocationDto]) -> AppResult<()> {
        let first = sources
            .first()
            .ok_or_else(|| AppError::validation("Nothing to copy"))?;
        if sources.iter().all(|s| s.kind != LocationKind::Device) {
            return write_file_list(sources.iter().map(|s| s.path.as_str()));
        }
        let device_id = first
            .device_id
            .filter(|_| first.kind == LocationKind::Device)
            .ok_or_else(|| AppError::validation("Copy files of one place at a time"))?;
        let (folder, _) = split(&first.path)?;
        let names = sources
            .iter()
            .map(|source| {
                let (parent, name) = split(&source.path)?;
                if source.device_id != Some(device_id) || parent != folder {
                    return Err(AppError::validation("Copy files of one folder at a time"));
                }
                Ok(name.to_string())
            })
            .collect::<AppResult<Vec<_>>>()?;
        let serial = self.devices.require_connected(device_id)?.serial;
        write_device_files(&serial, folder, &names)
    }

    /// Shows the PC folder a paste went to.
    pub fn open_paste_folder(&self, id: Uuid) -> AppResult<()> {
        let folder = self.get_paste(id)?.destination;
        if folder.kind == LocationKind::Device || !Path::new(&folder.path).is_dir() {
            return Err(AppError::new(codes::FOLDER_NOT_FOUND, "The folder is gone"));
        }
        std::process::Command::new("explorer.exe")
            .arg(&folder.path)
            .spawn()?;
        Ok(())
    }

    /// The device and the folder the files are in; nothing when it is not ready or does not match exactly.
    fn origin_of(&self, files: &DeviceFiles) -> Option<(Device, String)> {
        let device = self.devices.ready_android(&files.serial)?;
        let folder = match &files.folder {
            DeviceFolder::Path(path) => path.clone(),
            DeviceFolder::Explorer { storage, folders } => {
                to_device_path(storage, folders, &device.storage_roots)?
            }
        };
        Some((device, folder))
    }

    /// Where an Explorer paste goes on the device; nothing when it does not match exactly.
    fn target_on_device(&self, route: &PasteRoute) -> Option<(Device, LocationDto)> {
        let PasteRoute::ToDevice {
            serial,
            storage,
            folders,
            ..
        } = route
        else {
            return None;
        };
        let device = self.devices.ready_android(serial)?;
        let target = LocationDto {
            kind: LocationKind::Device,
            device_id: Some(device.id),
            path: to_device_path(storage, folders, &device.storage_roots)?,
        };
        Some((device, target))
    }

    fn can_paste(&self, source: &str, target: &str, cut: bool) -> bool {
        // Network, optical, and other places have no drive here.
        let drive = |path| self.devices.drive_of(path).map(|drive| drive.id);
        let (Some(from), Some(to)) = (drive(source), drive(target)) else {
            return false;
        };
        pastes_on_pc(source, target, from == to, cut)
    }

    /// The names came from Explorer; the device has the last word.
    fn accepts(&self, request: &PasteRequest) -> bool {
        match &request.route {
            PasteRoute::ToDevice { sources, .. } => {
                let Some((device, target)) = self.target_on_device(&request.route) else {
                    return false;
                };
                let Ok(quoted) = quote_for_device_shell(&target.path) else {
                    return false;
                };
                !existing(sources.clone()).is_empty()
                    && self
                        .devices
                        .adb_runner()
                        .shell_status(&device.serial, &format!("[ -d {quoted} ]"))
                        .is_ok_and(|(_, status)| status == Some(0))
            }
            PasteRoute::OnThisPc { sources, target } => {
                let sources = existing(sources.clone());
                !sources.is_empty()
                    && Path::new(target).is_dir()
                    && sources.iter().all(|s| {
                        // A copy next to its original gets another name, and Windows has begun with its own.
                        self.can_paste(s, target, request.cut)
                            && !(request.started_by_windows && is_in(s, target))
                    })
                    // Windows is writing there already, and a slow stick may not answer a second time.
                    && (request.started_by_windows || can_add_to(target))
            }
            PasteRoute::FromDevice { files, target } => {
                let Some((device, folder)) = self.origin_of(files) else {
                    return false;
                };
                Path::new(target).is_dir()
                    && self
                        .still_there(&device.serial, &folder, &files.names)
                        .is_ok_and(|there| {
                            // A move Windows began may have taken some of them already.
                            there.len() == files.names.len()
                                || (request.started_by_windows && request.cut)
                        })
            }
        }
    }

    /// The names that are in the device's folder.
    fn still_there(&self, serial: &str, folder: &str, names: &[String]) -> AppResult<Vec<String>> {
        let quoted = names
            .iter()
            .map(|name| quote_for_device_shell(&format!("./{name}")))
            .collect::<AppResult<Vec<_>>>()?;
        let head = format!("cd {} && for f in", quote_for_device_shell(folder)?);
        let tail = "; do if [ -e \"$f\" ] || [ -L \"$f\" ]; then echo 1; else echo 0; fi; done";
        let mut answers = Vec::with_capacity(names.len());
        for command in chunked(&head, quoted.into_iter(), tail) {
            let (output, _) = self.devices.adb_runner().shell_status(serial, &command)?;
            answers.extend(output.lines().map(|line| line == "1"));
        }
        Ok(names
            .iter()
            .zip(answers)
            .filter(|(_, there)| *there)
            .map(|(name, _)| name.clone())
            .collect())
    }

    fn start_from_explorer(&self, request: PasteRequest) {
        let ends = match &request.route {
            PasteRoute::ToDevice { sources, .. } => self
                .target_on_device(&request.route)
                .map(|(_, target)| (pc_locations(existing(sources.clone())), target)),
            PasteRoute::OnThisPc { sources, target } => Some((
                pc_locations(existing(sources.clone())),
                pc_locations(vec![target.clone()]).swap_remove(0),
            )),
            PasteRoute::FromDevice { files, target } => {
                self.origin_of(files).map(|(device, folder)| {
                    let mut names = files.names.clone();
                    if request.started_by_windows && request.cut {
                        // What Windows moved is on the PC already.
                        names = self
                            .still_there(&device.serial, &folder, &names)
                            .unwrap_or(names);
                    }
                    let target = pc_locations(vec![target.clone()]).swap_remove(0);
                    (on_device(&device, &folder, &names), target)
                })
            }
        };
        let Some((sources, target)) = ends else {
            tracing::warn!("the device left before the paste started");
            return;
        };
        if sources.is_empty() {
            return;
        }
        // The user is in Explorer: only the small copy window belongs in front.
        self.minimize_main_window();
        // Windows had made the folder and sent a few files, so there is nothing to ask: send the rest. Unless
        // it was asking itself.
        let policy =
            (request.started_by_windows && !request.asked).then_some(ConflictPolicy::Resume);
        if let Err(error) = self.begin_paste(sources, target, request.cut, policy) {
            tracing::error!(%error, "paste from Explorer could not start");
        }
    }
}

fn split(path: &str) -> AppResult<(&str, &str)> {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .filter(|(_, name)| !name.is_empty())
        .map(|(folder, name)| (if folder.is_empty() { "/" } else { folder }, name))
        .ok_or_else(|| AppError::validation("Choose files or folders below the root"))
}

fn on_device(device: &Device, folder: &str, names: &[String]) -> Vec<LocationDto> {
    names
        .iter()
        .map(|name| LocationDto {
            kind: LocationKind::Device,
            device_id: Some(device.id),
            path: in_folder(folder, name),
        })
        .collect()
}

/// Answers the Explorer watch without keeping the service alive.
pub(super) struct Takeover(pub Weak<ShellService>);

impl PasteHandler for Takeover {
    fn is_ready(&self, serial: &str) -> bool {
        self.0
            .upgrade()
            .is_some_and(|s| s.devices.ready_android(serial).is_some())
    }

    fn can_paste(&self, source: &str, target: &str, cut: bool) -> bool {
        self.0
            .upgrade()
            .is_some_and(|s| s.can_paste(source, target, cut))
    }

    fn accepts(&self, request: &PasteRequest) -> bool {
        self.0.upgrade().is_some_and(|s| s.accepts(request))
    }

    fn start(&self, request: PasteRequest) {
        if let Some(service) = self.0.upgrade() {
            service.start_from_explorer(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_device_paths_and_joins_them_again() {
        assert_eq!(split("/sdcard/DCIM/").unwrap(), ("/sdcard", "DCIM"));
        assert_eq!(split("/sdcard").unwrap(), ("/", "sdcard"));
        assert!(split("/").is_err());
        assert_eq!(in_folder("/", "sdcard"), "/sdcard");
        assert_eq!(in_folder("/sdcard/", "a b"), "/sdcard/a b");
    }
}
