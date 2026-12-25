//! Saved folders (copyhare-docs: core/services/browse/bookmarks.md).

use crate::constants::browse::BOOKMARK_LABEL_MAX_LENGTH;
use crate::dtos::browse::BookmarkDto;
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::errors::{AppError, AppResult};
use crate::models::browse::Bookmark;
use crate::repositories::browse::BookmarkRepository;
use crate::repositories::common::Database;
use crate::services::devices::DeviceService;
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

pub struct BookmarkService {
    db: Arc<Database>,
    devices: Arc<DeviceService>,
}

impl BookmarkService {
    pub fn new(db: Arc<Database>, devices: Arc<DeviceService>) -> Self {
        Self { db, devices }
    }

    fn repo(&self) -> BookmarkRepository<'_> {
        BookmarkRepository::new(&self.db)
    }

    /// Every bookmark in order, with whether its device can be opened now.
    pub fn list_bookmarks(&self) -> AppResult<Vec<BookmarkDto>> {
        let listed = self.devices.list_devices();
        Ok(self
            .repo()
            .list_ordered()?
            .into_iter()
            .map(|b| {
                let (available, name) = match (b.location.kind, b.location.device_id) {
                    (LocationKind::Pc, _) => (true, None),
                    (_, Some(id)) => (
                        self.devices.require_connected(id).is_ok(),
                        listed
                            .iter()
                            .find(|d| d.id == id)
                            .map(|d| d.display_name.clone()),
                    ),
                    (_, None) => (false, None),
                };
                to_dto(b, available, name)
            })
            .collect())
    }

    /// Saves a folder last in the list; the same folder again returns the bookmark it already has.
    pub fn add_bookmark(
        &self,
        location: &LocationDto,
        label: Option<&str>,
    ) -> AppResult<BookmarkDto> {
        let repo = self.repo();
        let saved = match repo.find_by_location(location)? {
            Some(existing) => existing,
            None => {
                let label = check_label(label.unwrap_or(&folder_name(&location.path)))?;
                repo.insert(Bookmark::new(location.clone(), label, repo.next_order()?))?
            }
        };
        self.one(saved.base.id)
    }

    pub fn rename_bookmark(&self, id: Uuid, label: &str) -> AppResult<BookmarkDto> {
        let repo = self.repo();
        let mut bookmark = repo
            .find_by_id(id)?
            .ok_or_else(|| AppError::not_found("bookmark"))?;
        bookmark.label = check_label(label)?;
        repo.update(bookmark)?;
        self.one(id)
    }

    /// Saves a new order; the list must hold every bookmark once.
    pub fn reorder_bookmarks(&self, ids: &[Uuid]) -> AppResult<Vec<BookmarkDto>> {
        let current: HashSet<Uuid> = self
            .repo()
            .list_ordered()?
            .iter()
            .map(|b| b.base.id)
            .collect();
        let given: HashSet<Uuid> = ids.iter().copied().collect();
        if given.len() != ids.len() || given != current {
            return Err(AppError::validation(
                "The order must hold every bookmark once",
            ));
        }
        self.repo().reorder(ids)?;
        self.list_bookmarks()
    }

    /// Removes a bookmark; the folder itself is never touched.
    pub fn remove_bookmark(&self, id: Uuid) -> AppResult<()> {
        let repo = self.repo();
        repo.find_by_id(id)?
            .ok_or_else(|| AppError::not_found("bookmark"))?;
        repo.soft_delete(id)
    }

    fn one(&self, id: Uuid) -> AppResult<BookmarkDto> {
        self.list_bookmarks()?
            .into_iter()
            .find(|b| b.id == id)
            .ok_or_else(|| AppError::not_found("bookmark"))
    }
}

fn to_dto(b: Bookmark, is_available: bool, device_name: Option<String>) -> BookmarkDto {
    BookmarkDto {
        id: b.base.id,
        location: b.location,
        label: b.label,
        order: b.order,
        is_available,
        device_name,
    }
}

/// The last part of a path, or the path itself at a root (`D:\`, `/sdcard`).
fn folder_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty() && !n.ends_with(':'))
        .map_or_else(|| path.to_string(), str::to_string)
}

fn check_label(label: &str) -> AppResult<String> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > BOOKMARK_LABEL_MAX_LENGTH {
        return Err(AppError::validation("Labels are 1 to 60 characters"));
    }
    Ok(label.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::codes;
    use crate::services::devices::tests as device_tests;

    fn pc(path: &str) -> LocationDto {
        LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: path.into(),
        }
    }

    #[test]
    fn adds_renames_reorders_and_removes() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let service = BookmarkService::new(db, Arc::new(device_tests::service()));
        let games = service.add_bookmark(&pc(r"D:\Games\"), None).unwrap();
        assert_eq!(games.label, "Games");
        assert!(games.is_available);
        assert_eq!(
            service
                .add_bookmark(&pc(r"d:\games\"), Some("x"))
                .unwrap()
                .id,
            games.id
        );
        let drive = service.add_bookmark(&pc(r"E:\"), None).unwrap();
        assert_eq!(drive.label, r"E:\");

        let device = LocationDto {
            kind: LocationKind::Device,
            device_id: Some(Uuid::now_v7()),
            path: "/sdcard/Library".into(),
        };
        let library = service.add_bookmark(&device, None).unwrap();
        assert!(!library.is_available);
        assert_eq!(library.order, 2);

        assert_eq!(
            service
                .rename_bookmark(games.id, &"x".repeat(61))
                .unwrap_err()
                .code,
            codes::VALIDATION_FAILED
        );
        assert_eq!(
            service.rename_bookmark(games.id, " Play ").unwrap().label,
            "Play"
        );

        assert_eq!(
            service.reorder_bookmarks(&[games.id]).unwrap_err().code,
            codes::VALIDATION_FAILED
        );
        let order = service
            .reorder_bookmarks(&[library.id, drive.id, games.id])
            .unwrap();
        assert_eq!(order[0].id, library.id);

        service.remove_bookmark(drive.id).unwrap();
        assert_eq!(service.list_bookmarks().unwrap().len(), 2);
        assert_eq!(
            service.remove_bookmark(drive.id).unwrap_err().code,
            codes::NOT_FOUND
        );
    }
}
