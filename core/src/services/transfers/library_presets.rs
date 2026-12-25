//! Saved destinations on a device (copyhare-docs: core/services/transfers/transfers.md).

use super::transfer_service::TransferService;
use crate::constants::transfers::PRESET_LABEL_MAX_LENGTH;
use crate::dtos::transfers::{LibraryPresetDto, SavePresetDto};
use crate::errors::{AppError, AppResult, codes};
use crate::models::common::BaseEntity;
use crate::models::transfers::LibraryPreset;
use crate::repositories::transfers::LibraryPresetRepository;
use crate::services::browse::{is_restricted_device_path, normalize_device_path};
use crate::utilities::common::paths::quote_for_device_shell;
use uuid::Uuid;

impl TransferService {
    pub fn list_presets(&self, device_id: Uuid) -> AppResult<Vec<LibraryPresetDto>> {
        Ok(LibraryPresetRepository::new(&self.db)
            .list_by_device(device_id)?
            .into_iter()
            .map(LibraryPresetDto::from)
            .collect())
    }

    pub fn save_preset(&self, dto: SavePresetDto) -> AppResult<LibraryPresetDto> {
        let label = dto.label.trim().to_string();
        if label.is_empty() || label.chars().count() > PRESET_LABEL_MAX_LENGTH {
            return Err(AppError::validation(format!(
                "Labels are 1 to {PRESET_LABEL_MAX_LENGTH} characters"
            )));
        }
        let path = normalize_device_path(dto.destination_path.trim());
        if !path.starts_with('/') {
            return Err(AppError::validation("The path must start with /"));
        }
        quote_for_device_shell(&path)?;
        let android = self
            .devices
            .require_connected(dto.device_id)
            .ok()
            .and_then(|d| d.android_version)
            .and_then(|v| v.split('.').next()?.parse().ok())
            .or(Some(u32::MAX));
        let roots = vec![crate::constants::browse::DEVICE_INTERNAL_ROOT.to_string()];
        if is_restricted_device_path(&path, &roots, android) {
            return Err(AppError::new(
                codes::DEVICE_PATH_RESTRICTED,
                "Android does not allow writing there",
            ));
        }
        let repo = LibraryPresetRepository::new(&self.db);
        if repo.exists_label(dto.device_id, &label, dto.id)? {
            return Err(AppError::new(
                codes::PRESET_LABEL_TAKEN,
                "Another preset on this device has this label",
            ));
        }
        let saved = match dto.id {
            Some(id) => {
                let mut preset = repo.find_by_id(id)?.ok_or_else(|| {
                    AppError::new(codes::PRESET_NOT_FOUND, "No preset has this id")
                })?;
                preset.label = label;
                preset.destination_path = path;
                preset.content_hint = dto.content_hint;
                preset.policy = dto.policy;
                repo.update(preset)?
            }
            None => repo.insert(LibraryPreset {
                base: BaseEntity::default(),
                device_id: dto.device_id,
                label,
                destination_path: path,
                content_hint: dto.content_hint,
                policy: dto.policy,
                last_used_at: None,
                use_count: 0,
            })?,
        };
        Ok(saved.into())
    }

    pub fn delete_preset(&self, id: Uuid) -> AppResult<()> {
        let repo = LibraryPresetRepository::new(&self.db);
        if repo.find_by_id(id)?.is_none() {
            return Err(AppError::new(
                codes::PRESET_NOT_FOUND,
                "No preset has this id",
            ));
        }
        repo.soft_delete(id)
    }
}
