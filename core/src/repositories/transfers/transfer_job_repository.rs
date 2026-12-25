//! Transfer jobs (copyhare-docs: core/repositories/transfers/transfer-job.md).

use crate::constants::transfers::{ESTIMATE_COPIES, ESTIMATE_MIN_TIME};
use crate::engines::transfers::speed_gate::SpeedChoice;
use crate::engines::transfers::time_estimate::PastCopy;
use crate::enums::transfers::{TransferDirection, TransferStatus};
use crate::errors::{AppError, AppResult};
use crate::models::common::{db_now, to_db_time};
use crate::models::transfers::{SavedRun, TransferCounters, TransferJob, TransferReport};
use crate::repositories::common::{BASE_COLUMNS, BaseRepository, Database, Entity};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params, params_from_iter};
use uuid::Uuid;

const ACTIVE: &[TransferStatus] = &[
    TransferStatus::Queued,
    TransferStatus::Preparing,
    TransferStatus::Running,
    TransferStatus::Paused,
    TransferStatus::WaitingForDevice,
    TransferStatus::Verifying,
];

const ENDED: &[TransferStatus] = &[
    TransferStatus::Completed,
    TransferStatus::CompletedWithIssues,
    TransferStatus::Failed,
    TransferStatus::Cancelled,
];

/// An ended job as history lists it; its report is not read.
pub struct FinishedJob {
    pub job: TransferJob,
    pub duration_ms: u64,
    pub average_speed: u64,
}

pub struct TransferJobRepository<'a> {
    db: &'a Database,
    base: BaseRepository<'a, TransferJob>,
}

impl<'a> TransferJobRepository<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self {
            db,
            base: BaseRepository::new(db),
        }
    }

    pub fn find_by_id(&self, id: Uuid) -> AppResult<Option<TransferJob>> {
        self.base.find_by_id(id)
    }

    pub fn insert(&self, job: TransferJob) -> AppResult<TransferJob> {
        self.base.insert(job)
    }

    pub fn update(&self, job: TransferJob) -> AppResult<TransferJob> {
        self.base.update(job)
    }

    /// Jobs in any of `statuses`, for one device key when given, oldest first.
    pub fn find_by_statuses(
        &self,
        statuses: &[TransferStatus],
        device_key: Option<&str>,
    ) -> AppResult<Vec<TransferJob>> {
        let marks = vec!["?"; statuses.len()].join(", ");
        let mut sql = format!(
            "SELECT * FROM {} WHERE deleted_at IS NULL AND status IN ({marks})",
            TransferJob::TABLE
        );
        let mut values: Vec<String> = statuses.iter().map(|s| s.as_str().to_string()).collect();
        if let Some(key) = device_key {
            sql.push_str(" AND device_key = ?");
            values.push(key.to_string());
        }
        sql.push_str(" ORDER BY created_at, id");
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map(rusqlite::params_from_iter(values), TransferJob::from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Jobs that are not final, in queue order.
    pub fn find_active(&self) -> AppResult<Vec<TransferJob>> {
        self.find_by_statuses(ACTIVE, None)
    }

    pub fn find_active_by_device_key(&self, device_key: &str) -> AppResult<Vec<TransferJob>> {
        self.find_by_statuses(ACTIVE, Some(device_key))
    }

    /// An active job with the same normalized sources and destination (a copy and a move count as the same).
    pub fn find_duplicate(&self, request_key: &str) -> AppResult<Option<TransferJob>> {
        Ok(self
            .find_active()?
            .into_iter()
            .find(|job| job.request_key == request_key))
    }

    /// Sets status and error code, and the start or finish time when the status calls for it.
    pub fn update_status(
        &self,
        id: Uuid,
        status: TransferStatus,
        error_code: Option<&str>,
    ) -> AppResult<TransferJob> {
        let now = db_now();
        let sql = format!(
            "UPDATE {} SET status = ?1, error_code = ?2, updated_at = ?3, \
             started_at = CASE WHEN ?4 AND started_at IS NULL THEN ?3 ELSE started_at END, \
             finished_at = CASE WHEN ?5 THEN ?3 ELSE finished_at END \
             WHERE id = ?6 AND deleted_at IS NULL",
            TransferJob::TABLE
        );
        let starts = status == TransferStatus::Running;
        let finishes = !status.is_active();
        let changed = self.db.with_conn(|c| {
            Ok(c.execute(
                &sql,
                params![
                    status.as_str(),
                    error_code,
                    to_db_time(now),
                    starts,
                    finishes,
                    id.to_string()
                ],
            )?)
        })?;
        if changed == 0 {
            return Err(AppError::not_found(TransferJob::TABLE));
        }
        self.find_by_id(id)?
            .ok_or_else(|| AppError::not_found(TransferJob::TABLE))
    }

    /// Saves which transfer goes first and its limit, and nothing else: the run saves the rest meanwhile.
    pub fn save_speed(&self, id: Uuid, speed: SpeedChoice) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET goes_first = ?1, speed_limit = ?2, updated_at = ?3 WHERE id = ?4",
            TransferJob::TABLE
        );
        let limit = speed.limit.min(i64::MAX as u64) as i64;
        self.db.with_conn(|c| {
            let now = to_db_time(db_now());
            c.execute(&sql, params![speed.first, limit, now, id.to_string()])?;
            Ok(())
        })
    }

    /// Saves the counters without touching the status.
    pub fn save_counters(&self, id: Uuid, counters: &TransferCounters) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET total_bytes = ?1, total_files = ?2, sent_bytes = ?3, sent_files = ?4, \
             already_there_files = ?5, already_there_bytes = ?6, skipped_files = ?7, failed_files = ?8, \
             removed_originals = ?9, kept_originals = ?10, updated_at = ?11 WHERE id = ?12",
            TransferJob::TABLE
        );
        let n = |v: u64| v.min(i64::MAX as u64) as i64;
        self.db.with_conn(|c| {
            c.execute(
                &sql,
                params![
                    n(counters.total_bytes),
                    n(counters.total_files),
                    n(counters.sent_bytes),
                    n(counters.sent_files),
                    n(counters.already_there_files),
                    n(counters.already_there_bytes),
                    n(counters.skipped_files),
                    n(counters.failed_files),
                    n(counters.removed_originals),
                    n(counters.kept_originals),
                    to_db_time(db_now()),
                    id.to_string()
                ],
            )?;
            Ok(())
        })
    }

    /// Keeps the finished job's report, what history lists and searches, and `kept` for a later resume.
    pub fn save_report(
        &self,
        id: Uuid,
        report: &TransferReport,
        search_text: &str,
        kept: Option<&SavedRun>,
    ) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET report = ?1, duration_ms = ?2, average_speed = ?3, search_text = ?4, \
             run_so_far = ?5, updated_at = ?6 WHERE id = ?7",
            TransferJob::TABLE
        );
        let n = |v: u64| v.min(i64::MAX as u64) as i64;
        let (report_json, kept) = (to_json(report)?, kept.map(to_json).transpose()?);
        self.db.with_conn(|c| {
            c.execute(
                &sql,
                params![
                    report_json,
                    n(report.duration_ms),
                    n(report.average_speed),
                    search_text,
                    kept,
                    to_db_time(db_now()),
                    id.to_string()
                ],
            )?;
            Ok(())
        })
    }

    /// Keeps what a job that has not ended measured so far.
    pub fn save_run_so_far(&self, id: Uuid, run: &SavedRun) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET run_so_far = ?1 WHERE id = ?2",
            TransferJob::TABLE
        );
        let json = to_json(run)?;
        self.db.with_conn(|c| {
            c.execute(&sql, params![json, id.to_string()])?;
            Ok(())
        })
    }

    pub fn run_so_far(&self, id: Uuid) -> AppResult<Option<SavedRun>> {
        let sql = format!(
            "SELECT run_so_far FROM {} WHERE id = ?1",
            TransferJob::TABLE
        );
        let json: Option<String> = self.db.with_conn(|c| {
            let found = c.query_row(&sql, [id.to_string()], |row| row.get(0));
            Ok(found.optional()?.flatten())
        })?;
        Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
    }

    // ----- History -----

    /// Ended jobs, the last one first, without their reports. Every word must be in the search text.
    pub fn search_finished(
        &self,
        words: &[String],
        statuses: &[TransferStatus],
        limit: u32,
        offset: u64,
    ) -> AppResult<(Vec<FinishedJob>, u64)> {
        let statuses = if statuses.is_empty() { ENDED } else { statuses };
        let marks = vec!["?"; statuses.len()].join(", ");
        let mut condition = format!("deleted_at IS NULL AND status IN ({marks})");
        condition.push_str(&" AND instr(search_text, ?) > 0".repeat(words.len()));
        let mut values: Vec<String> = statuses.iter().map(|s| s.as_str().to_string()).collect();
        values.extend(words.iter().cloned());
        let columns: Vec<&str> = BASE_COLUMNS
            .iter()
            .chain(TransferJob::COLUMNS)
            .copied()
            .map(|name| {
                if name == "report" {
                    "NULL AS report"
                } else {
                    name
                }
            })
            .collect();
        let table = TransferJob::TABLE;
        let count_sql = format!("SELECT count(*) FROM {table} WHERE {condition}");
        let rows_sql = format!(
            "SELECT {}, duration_ms, average_speed FROM {table} WHERE {condition} \
             ORDER BY finished_at DESC, id DESC LIMIT {limit} OFFSET {offset}",
            columns.join(", ")
        );
        self.db.with_conn(|c| {
            let total: i64 = c.query_row(&count_sql, params_from_iter(&values), |r| r.get(0))?;
            let mut statement = c.prepare(&rows_sql)?;
            let rows = statement
                .query_map(params_from_iter(&values), |row| {
                    Ok(FinishedJob {
                        job: TransferJob::from_row(row)?,
                        duration_ms: row.get::<_, i64>("duration_ms")?.max(0) as u64,
                        average_speed: row.get::<_, i64>("average_speed")?.max(0) as u64,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((rows, total.max(0) as u64))
        })
    }

    /// The latest completed copies of `device_key` in this direction, the last one first. Copies with a speed
    /// limit and very short ones say little about the speed and are left out.
    pub fn find_past_copies(
        &self,
        device_key: &str,
        direction: TransferDirection,
    ) -> AppResult<Vec<PastCopy>> {
        let sql = format!(
            "SELECT sent_bytes, sent_files, duration_ms FROM {} \
             WHERE deleted_at IS NULL AND device_key = ?1 AND direction = ?2 AND status = ?3 \
             AND speed_limit = 0 AND duration_ms >= ?4 AND sent_bytes > 0 \
             ORDER BY finished_at DESC, id DESC LIMIT {ESTIMATE_COPIES}",
            TransferJob::TABLE
        );
        self.db.with_conn(|c| {
            let n = |v: i64| v.max(0) as u64;
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map(
                    params![
                        device_key,
                        direction.as_str(),
                        TransferStatus::Completed.as_str(),
                        ESTIMATE_MIN_TIME.as_millis() as i64
                    ],
                    |row| {
                        Ok(PastCopy {
                            bytes: n(row.get(0)?),
                            files: n(row.get(1)?),
                            millis: n(row.get(2)?),
                        })
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Ended jobs from before history, whose search text is still empty.
    pub fn find_without_search_text(&self) -> AppResult<Vec<TransferJob>> {
        let sql = format!(
            "SELECT * FROM {} WHERE deleted_at IS NULL AND search_text = '' AND report IS NOT NULL",
            TransferJob::TABLE
        );
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map([], TransferJob::from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn save_search_text(&self, id: Uuid, text: &str) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET search_text = ?1 WHERE id = ?2",
            TransferJob::TABLE
        );
        self.db.with_conn(|c| {
            c.execute(&sql, params![text, id.to_string()])?;
            Ok(())
        })
    }

    /// Deletes one ended job, or all of them, for good. Jobs that have not ended always stay.
    pub fn delete_finished(&self, id: Option<Uuid>) -> AppResult<usize> {
        let marks = vec!["?"; ENDED.len()].join(", ");
        let mut sql = format!(
            "DELETE FROM {} WHERE status IN ({marks})",
            TransferJob::TABLE
        );
        let mut values: Vec<String> = ENDED.iter().map(|s| s.as_str().to_string()).collect();
        if let Some(id) = id {
            sql.push_str(" AND id = ?");
            values.push(id.to_string());
        }
        self.db
            .with_conn(|c| Ok(c.execute(&sql, params_from_iter(values))?))
    }

    /// How many jobs ended before `time`. One without an end time never counts.
    pub fn count_finished_before(&self, time: DateTime<Utc>) -> AppResult<usize> {
        let sql = format!("SELECT count(*) FROM {}", ended_before());
        self.db.with_conn(|c| {
            let count: i64 = c.query_row(&sql, [to_db_time(time)], |r| r.get(0))?;
            Ok(usize::try_from(count).unwrap_or(0))
        })
    }

    /// Deletes the jobs that ended before `time` for good.
    pub fn delete_finished_before(&self, time: DateTime<Utc>) -> AppResult<usize> {
        let sql = format!("DELETE FROM {}", ended_before());
        self.db
            .with_conn(|c| Ok(c.execute(&sql, [to_db_time(time)])?))
    }
}

fn ended_before() -> String {
    let ended: Vec<String> = ENDED.iter().map(|s| format!("'{}'", s.as_str())).collect();
    format!(
        "{} WHERE status IN ({}) AND finished_at < ?1",
        TransferJob::TABLE,
        ended.join(", ")
    )
}

fn to_json<T: serde::Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value).map_err(|e| AppError::internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::browse::job_for_test as job;

    /// Only whole, long enough copies without a limit, of the same place and direction, the last one first.
    #[test]
    fn finds_the_copies_an_estimate_can_use() {
        let db = Database::open_in_memory().unwrap();
        let jobs = TransferJobRepository::new(&db);
        let add = |bytes: u64, seconds: i64, change: &dyn Fn(&mut TransferJob)| {
            let mut copy = job(r"D:\Games", TransferStatus::Completed);
            copy.counters.sent_bytes = bytes;
            copy.counters.sent_files = 5;
            copy.finished_at = Some(db_now() + chrono::Duration::seconds(bytes as i64));
            change(&mut copy);
            let id = jobs.insert(copy).unwrap().base.id;
            db.with_conn(|c| {
                c.execute(
                    "UPDATE transfer_jobs SET duration_ms = ?1 WHERE id = ?2",
                    params![seconds * 1000, id.to_string()],
                )?;
                Ok(())
            })
            .unwrap();
        };
        add(1, 10, &|_| {});
        add(2, 20, &|_| {});
        add(3, 1, &|_| {});
        add(4, 10, &|j| j.status = TransferStatus::Cancelled);
        add(5, 10, &|j| j.speed.limit = 5_000_000);
        add(6, 10, &|j| j.device_key = "other".into());
        add(7, 10, &|j| j.direction = TransferDirection::DeviceToPc);
        let past = jobs
            .find_past_copies("thor", TransferDirection::PcToDevice)
            .unwrap();
        let found: Vec<(u64, u64)> = past.iter().map(|c| (c.bytes, c.millis)).collect();
        assert_eq!(found, [(2, 20_000), (1, 10_000)]);
    }
}
