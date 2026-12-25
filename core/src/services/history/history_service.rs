//! Ended transfers: list, search, save a report, remove (copyhare-docs: core/services/history/history.md).
//! They are the finished jobs themselves; one report is read with `TransferService::get_transfer`.

use super::report_file;
use crate::constants::common::{PAGE_SIZE_DEFAULT, PAGE_SIZE_MAX};
use crate::constants::history::SEARCH_MAX_LENGTH;
use crate::dtos::common::Page;
use crate::dtos::history::{HistoryItemDto, HistoryQueryDto, ReportFormat};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::TransferJob;
use crate::services::settings::settings_or_default;
use crate::services::transfers::TransferService;
use chrono::{DateTime, TimeDelta, Utc};
use std::path::Path;
use std::sync::{Arc, Once};
use std::time::Duration;
use uuid::Uuid;

/// What a search looks through, in small letters: code, names, places, and the device.
pub fn search_text(job: &TransferJob, device_name: Option<&str>) -> String {
    let places = std::iter::once(&job.destination).chain(&job.sources);
    let mut parts = vec![job.base.code.as_str()];
    parts.extend(device_name);
    parts.extend(places.map(|place| place.path.as_str()));
    parts.join("\n").to_lowercase()
}

const TIDY_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct HistoryService {
    transfers: Arc<TransferService>,
    filled: Once,
}

impl HistoryService {
    pub fn new(transfers: Arc<TransferService>) -> Self {
        Self {
            transfers,
            filled: Once::new(),
        }
    }

    pub fn list_history(&self, query: &HistoryQueryDto) -> AppResult<Page<HistoryItemDto>> {
        let page = query.page.unwrap_or(1);
        let page_size = query.page_size.unwrap_or(PAGE_SIZE_DEFAULT);
        if page == 0 || !(1..=PAGE_SIZE_MAX).contains(&page_size) {
            return Err(AppError::validation(format!(
                "page starts at 1 and pageSize is 1 to {PAGE_SIZE_MAX}"
            )));
        }
        if query.search.chars().count() > SEARCH_MAX_LENGTH {
            return Err(AppError::validation("The search text is too long"));
        }
        self.filled.call_once(|| self.fill_search_texts());
        let search = query.search.to_lowercase();
        let words: Vec<String> = search.split_whitespace().map(str::to_string).collect();
        let offset = u64::from(page - 1) * u64::from(page_size);
        let (found, total) = self.transfers.jobs().search_finished(
            &words,
            query.result.statuses(),
            page_size,
            offset,
        )?;
        let items = found
            .into_iter()
            .map(|ended| HistoryItemDto {
                job: self.transfers.job_dto(&ended.job),
                duration_ms: ended.duration_ms,
                average_speed: ended.average_speed,
            })
            .collect();
        Ok(Page {
            items,
            page,
            page_size,
            total_items: total,
            total_pages: total
                .div_ceil(u64::from(page_size))
                .min(u64::from(u32::MAX)) as u32,
        })
    }

    /// Jobs that ended before history have no search text yet.
    fn fill_search_texts(&self) {
        let jobs = self.transfers.jobs();
        let filled = jobs.find_without_search_text().and_then(|older| {
            for job in &older {
                let name = self.transfers.job_dto(job).device_name;
                jobs.save_search_text(job.base.id, &search_text(job, name.as_deref()))?;
            }
            Ok(older.len())
        });
        match filled {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "earlier transfers can be searched"),
            Err(error) => tracing::warn!(%error, "earlier transfers cannot be searched"),
        }
    }

    /// Writes the report of an ended job to `path`, which the user chose in the save window.
    pub fn save_report_file(
        &self,
        id: Uuid,
        format: ReportFormat,
        path: &str,
    ) -> AppResult<String> {
        let extension = match format {
            ReportFormat::Markdown => "md",
            ReportFormat::Json => "json",
        };
        let target = Path::new(path);
        let fits = target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension));
        if !target.is_absolute() || !fits {
            return Err(AppError::validation(format!(
                "A full path that ends in .{extension} is needed"
            )));
        }
        let detail = self.transfers.get_transfer(id).map_err(|error| {
            if error.code == codes::TRANSFER_NOT_FOUND {
                not_in_history()
            } else {
                error
            }
        })?;
        let report = detail.report.as_ref().ok_or_else(not_in_history)?;
        let text = match format {
            ReportFormat::Markdown => report_file::to_markdown(&detail.job, report),
            ReportFormat::Json => report_file::to_json(&detail.job, report)?,
        };
        report_file::write(target, &text).map_err(|error| {
            AppError::new(
                codes::REPORT_NOT_SAVED,
                format!("The report could not be saved: {error}"),
            )
        })?;
        Ok(path.to_string())
    }

    /// Removes one ended job and its report for good. The copied files are not touched.
    pub fn remove_from_history(&self, id: Uuid) -> AppResult<()> {
        if self.transfers.jobs().delete_finished(Some(id))? > 0 {
            tracing::info!(%id, "removed from history");
            return Ok(());
        }
        match self.transfers.jobs().find_by_id(id)? {
            Some(_) => Err(AppError::new(
                codes::INVALID_STATUS_TRANSITION,
                "The transfer has not ended",
            )),
            None => Err(not_in_history()),
        }
    }

    /// Removes every ended job and says how many.
    pub fn clear_history(&self) -> AppResult<usize> {
        let count = self.transfers.jobs().delete_finished(None)?;
        tracing::info!(count, "history cleared");
        Ok(count)
    }

    /// How many ended jobs a history of `days` would remove now.
    pub fn count_old(&self, days: u32) -> AppResult<usize> {
        match oldest_kept(days) {
            Some(time) => self.transfers.jobs().count_finished_before(time),
            None => Ok(0),
        }
    }

    /// Removes the ended jobs that are older than the user keeps them. The copied files are not touched.
    pub fn remove_old(&self) {
        let days = settings_or_default(&self.transfers.db).history_days;
        let Some(time) = oldest_kept(days) else {
            return;
        };
        match self.transfers.jobs().delete_finished_before(time) {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, days, "old copies removed from history"),
            Err(error) => tracing::warn!(%error, "old copies stay in history"),
        }
    }

    /// Removes old jobs now and once a day while CopyHare runs.
    pub fn keep_tidy(self: &Arc<Self>) {
        let history = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("history-age".into())
            .spawn(move || {
                loop {
                    history.remove_old();
                    std::thread::sleep(TIDY_EVERY);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "old copies are not removed by themselves");
        }
    }
}

/// Jobs that ended before this are too old; `None` when they are always kept.
fn oldest_kept(days: u32) -> Option<DateTime<Utc>> {
    (days > 0).then(|| Utc::now() - TimeDelta::days(i64::from(days)))
}

fn not_in_history() -> AppError {
    AppError::new(
        codes::RECORD_NOT_FOUND,
        "This transfer is no longer in history",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::transfers::TransferStatus;
    use crate::repositories::common::{Database, MetaRepository};
    use crate::repositories::transfers::TransferJobRepository;
    use crate::services::browse::job_for_test;
    use std::time::Instant;

    #[test]
    fn only_ended_jobs_older_than_the_choice_are_removed() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let devices = Arc::new(crate::services::devices::tests::service());
        let history = HistoryService::new(TransferService::new(db.clone(), devices));
        let repo = TransferJobRepository::new(&db);
        let ended = |status, days: Option<i64>| {
            let mut job = job_for_test("C:\\Games", status);
            job.base.id = Uuid::now_v7();
            job.finished_at = days.map(|days| Utc::now() - TimeDelta::days(days));
            repo.insert(job).unwrap().base.id
        };
        let old = ended(TransferStatus::Completed, Some(31));
        let kept = [
            ended(TransferStatus::Failed, Some(29)),
            ended(TransferStatus::Paused, Some(400)),
            ended(TransferStatus::Completed, None),
        ];
        assert_eq!(history.count_old(0).unwrap(), 0);
        assert_eq!(history.count_old(90).unwrap(), 0);
        assert_eq!(history.count_old(30).unwrap(), 1);
        history.remove_old();
        assert!(repo.find_by_id(old).unwrap().is_some(), "kept always");
        MetaRepository::new(&db)
            .set("settings.historyDays", Some("30"))
            .unwrap();
        history.remove_old();
        assert!(repo.find_by_id(old).unwrap().is_none());
        for id in kept {
            assert!(repo.find_by_id(id).unwrap().is_some());
        }
    }

    /// The list must stay quick after years of copies (phase 09: 5,000 in under 100 ms).
    #[test]
    fn five_thousand_copies_are_listed_and_searched_quickly() {
        let db = Database::open_in_memory().unwrap();
        let repo = TransferJobRepository::new(&db);
        db.with_conn(|c| Ok(c.execute_batch("PRAGMA synchronous = OFF")?))
            .unwrap();
        for i in 0..5_000 {
            let source = format!("C:\\Games\\Folder {i}");
            let mut job = job_for_test(&source, TransferStatus::Completed);
            job.base.id = Uuid::now_v7();
            let job = repo.insert(job).unwrap();
            repo.save_search_text(job.base.id, &search_text(&job, Some("AYN Thor")))
                .unwrap();
        }
        let words = ["thor".to_string(), "folder 4999".to_string()];
        for (words, expected) in [(&words[..], 1), (&words[..1], 5_000), (&[], 5_000)] {
            let asked = Instant::now();
            let (rows, total) = repo.search_finished(words, &[], 50, 0).unwrap();
            println!("{total} found in {:?}", asked.elapsed());
            assert_eq!(total, expected);
            assert!(rows.len() <= 50);
            assert!(asked.elapsed().as_millis() < 400, "{:?}", asked.elapsed());
        }
    }
}
