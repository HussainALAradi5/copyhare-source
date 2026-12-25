//! When CopyHare looks for a new version and when it may install one
//! (copyhare-docs: core/services/common/updates.md). Asking, downloading, and installing are the shell's.

use crate::constants::common::{UPDATE_LOOK_EVERY_HOURS, UPDATE_RESTART_WITHIN_MINUTES};
use crate::enums::transfers::TransferStatus;
use crate::errors::{AppError, AppResult, codes};
use crate::models::common::{db_now, from_db_time, to_db_time};
use crate::repositories::common::{
    Database, KEY_FAILED_UPDATE, KEY_LAST_UPDATE_ANSWER, KEY_LAST_UPDATE_TRY, KEY_SELF_UPDATE,
    MetaRepository,
};
use crate::repositories::transfers::TransferJobRepository;
use crate::services::settings::settings_or_default;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Copies an update would cut short, or that would start in the middle of it. Paused ones wait anyway.
const IN_THE_WAY: &[TransferStatus] = &[
    TransferStatus::Queued,
    TransferStatus::Preparing,
    TransferStatus::Running,
    TransferStatus::Verifying,
    TransferStatus::WaitingForDevice,
];

#[derive(Serialize, Deserialize)]
struct FailedUpdate {
    version: String,
    at: DateTime<Utc>,
}

/// A version CopyHare installs, or has installed, without being asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelfUpdate {
    pub version: String,
    pub notes: String,
    at: DateTime<Utc>,
    /// The new version has started.
    done: bool,
}

pub struct UpdateRules {
    db: Arc<Database>,
}

impl UpdateRules {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }

    /// Whether to look without being asked: switched on, and not tried within the last day.
    pub fn should_look(&self) -> bool {
        settings_or_default(&self.db).look_for_updates
            && is_due(self.time(KEY_LAST_UPDATE_TRY), db_now())
    }

    /// When it was last known whether there is a newer version; a look without an answer does not count.
    pub fn last_answer(&self) -> Option<DateTime<Utc>> {
        self.time(KEY_LAST_UPDATE_ANSWER)
    }

    pub fn note_try(&self) {
        self.note(KEY_LAST_UPDATE_TRY);
    }

    pub fn note_answer(&self) {
        self.note(KEY_LAST_UPDATE_TRY);
        self.note(KEY_LAST_UPDATE_ANSWER);
    }

    fn time(&self, key: &str) -> Option<DateTime<Utc>> {
        let saved = MetaRepository::new(&self.db).get(key);
        saved.ok().flatten().and_then(|t| from_db_time(&t).ok())
    }

    fn note(&self, key: &str) {
        let now = to_db_time(db_now());
        if let Err(error) = MetaRepository::new(&self.db).set(key, Some(&now)) {
            tracing::warn!(%error, key, "the look for updates was not noted");
        }
    }

    /// An error while a copy runs or could start by itself.
    pub fn may_install(&self) -> AppResult<()> {
        let copies = TransferJobRepository::new(&self.db).find_by_statuses(IN_THE_WAY, None)?;
        if copies.is_empty() {
            return Ok(());
        }
        Err(AppError::new(
            codes::UPDATE_WHILE_COPYING,
            format!("{} copies are not done", copies.len()),
        ))
    }

    /// Whether `version` may be installed without being asked: switched on, nobody looks at CopyHare, no
    /// copy is under way or paused, and it did not fail within the last day.
    pub fn may_install_by_itself(&self, version: &str, window_open: bool) -> bool {
        let settings = settings_or_default(&self.db);
        if !settings.look_for_updates || !settings.install_updates || window_open {
            return false;
        }
        let failed = self.read::<FailedUpdate>(KEY_FAILED_UPDATE);
        if failed.is_some_and(|f| f.version == version && !is_due(Some(f.at), db_now())) {
            return false;
        }
        let none_paused = TransferJobRepository::new(&self.db)
            .find_by_statuses(&[TransferStatus::Paused], None)
            .is_ok_and(|jobs| jobs.is_empty());
        none_paused && self.may_install().is_ok()
    }

    /// Before the installer ends CopyHare. An error means that it must not start: nobody would learn of it.
    pub fn note_installing(&self, version: &str, notes: &str) -> AppResult<()> {
        self.write(
            KEY_SELF_UPDATE,
            &SelfUpdate {
                version: version.to_string(),
                notes: notes.to_string(),
                at: db_now(),
                done: false,
            },
        )
    }

    /// The version could not be installed by itself; the next try comes a day later.
    pub fn note_failed(&self, version: &str) {
        self.forget_self_update();
        let failed = FailedUpdate {
            version: version.to_string(),
            at: db_now(),
        };
        if let Err(error) = self.write(KEY_FAILED_UPDATE, &failed) {
            tracing::warn!(%error, "the failed update was not noted");
        }
    }

    /// Once at every start: whether the installer opened CopyHare again after an update by itself, so that
    /// it stays in the tray.
    pub fn started(&self, running: &str) -> bool {
        let Some(update) = self.read::<SelfUpdate>(KEY_SELF_UPDATE) else {
            return false;
        };
        if update.version != running {
            if update.done {
                self.forget_self_update();
            } else {
                tracing::warn!(update.version, "the update was not installed by itself");
                self.note_failed(&update.version);
            }
        } else if !update.done {
            let done = SelfUpdate {
                done: true,
                ..update.clone()
            };
            if let Err(error) = self.write(KEY_SELF_UPDATE, &done) {
                tracing::warn!(%error, "the update by itself was not noted");
            }
        }
        let since = db_now() - update.at;
        !update.done && (0..UPDATE_RESTART_WITHIN_MINUTES).contains(&since.num_minutes())
    }

    /// The version that came by itself, until [`Self::forget_self_update`].
    pub fn self_update(&self) -> Option<SelfUpdate> {
        self.read::<SelfUpdate>(KEY_SELF_UPDATE).filter(|u| u.done)
    }

    pub fn forget_self_update(&self) {
        if let Err(error) = MetaRepository::new(&self.db).set(KEY_SELF_UPDATE, None) {
            tracing::warn!(%error, "the update by itself was not forgotten");
        }
    }

    fn read<T: for<'a> Deserialize<'a>>(&self, key: &str) -> Option<T> {
        let saved = MetaRepository::new(&self.db).get(key).ok().flatten()?;
        serde_json::from_str(&saved).ok()
    }

    fn write(&self, key: &str, value: &impl Serialize) -> AppResult<()> {
        let text = serde_json::to_string(value)
            .map_err(|error| AppError::new(codes::DATABASE_ERROR, error.to_string()))?;
        MetaRepository::new(&self.db).set(key, Some(&text))
    }
}

/// A last look in the future means the clock was changed: look again.
fn is_due(last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last.is_none_or(|last| last > now || now - last >= TimeDelta::hours(UPDATE_LOOK_EVERY_HOURS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> UpdateRules {
        UpdateRules::new(Arc::new(Database::open_in_memory().unwrap()))
    }

    #[test]
    fn looks_once_a_day_and_after_a_changed_clock() {
        let now = db_now();
        assert!(is_due(None, now));
        assert!(!is_due(Some(now), now));
        assert!(!is_due(Some(now - TimeDelta::hours(23)), now));
        assert!(is_due(Some(now - TimeDelta::hours(24)), now));
        assert!(is_due(Some(now + TimeDelta::hours(1)), now));
    }

    #[test]
    fn a_try_and_an_answer_are_remembered_and_the_switch_counts() {
        let rules = rules();
        assert!(rules.should_look());
        rules.note_try();
        assert!(!rules.should_look());
        assert_eq!(rules.last_answer(), None, "nobody answered");
        rules.note_answer();
        assert!(rules.last_answer().is_some());
        let meta = MetaRepository::new(&rules.db);
        meta.set(KEY_LAST_UPDATE_TRY, Some("not a time")).unwrap();
        assert!(rules.should_look());
        meta.set("settings.lookForUpdates", Some("false")).unwrap();
        assert!(!rules.should_look());
    }

    fn installing_by_itself() -> UpdateRules {
        let rules = rules();
        let meta = MetaRepository::new(&rules.db);
        meta.set("settings.installUpdates", Some("true")).unwrap();
        rules
    }

    #[test]
    fn installs_by_itself_only_when_switched_on_and_nobody_looks() {
        assert!(
            !rules().may_install_by_itself("1.0.1", false),
            "off at first"
        );
        let rules = installing_by_itself();
        assert!(rules.may_install_by_itself("1.0.1", false));
        assert!(
            !rules.may_install_by_itself("1.0.1", true),
            "a window is open"
        );
        let meta = MetaRepository::new(&rules.db);
        meta.set("settings.lookForUpdates", Some("false")).unwrap();
        assert!(!rules.may_install_by_itself("1.0.1", false));
    }

    #[test]
    fn a_paused_copy_stops_only_an_update_by_itself() {
        use crate::services::browse::job_for_test as job;
        for (status, may) in [
            (TransferStatus::Paused, false),
            (TransferStatus::Running, false),
            (TransferStatus::Completed, true),
        ] {
            let rules = installing_by_itself();
            let jobs = TransferJobRepository::new(&rules.db);
            jobs.insert(job(r"D:\Games", status)).unwrap();
            assert_eq!(
                rules.may_install_by_itself("1.0.1", false),
                may,
                "{status:?}"
            );
        }
    }

    #[test]
    fn a_version_that_failed_waits_a_day_and_another_one_does_not() {
        let rules = installing_by_itself();
        rules.note_failed("1.0.1");
        assert!(!rules.may_install_by_itself("1.0.1", false));
        assert!(rules.may_install_by_itself("1.0.2", false));
        let yesterday = FailedUpdate {
            version: "1.0.1".into(),
            at: db_now() - TimeDelta::hours(25),
        };
        rules.write(KEY_FAILED_UPDATE, &yesterday).unwrap();
        assert!(rules.may_install_by_itself("1.0.1", false));
    }

    #[test]
    fn after_an_update_by_itself_it_starts_quietly_once_and_tells_until_read() {
        let rules = rules();
        assert!(!rules.started("1.0.0"));
        rules.note_installing("1.0.1", "Better.").unwrap();
        assert_eq!(rules.self_update(), None, "not before it is installed");
        assert!(rules.started("1.0.1"));
        assert!(!rules.started("1.0.1"), "the next start is the user's");
        let told = rules.self_update().unwrap();
        assert_eq!(
            (told.version.as_str(), told.notes.as_str()),
            ("1.0.1", "Better.")
        );
        assert!(!rules.started("1.0.2"));
        assert_eq!(rules.self_update(), None, "another version came since");
        rules.note_installing("1.0.3", "").unwrap();
        rules.started("1.0.3");
        rules.forget_self_update();
        assert_eq!(rules.self_update(), None);
    }

    #[test]
    fn an_installer_that_did_nothing_counts_as_failed() {
        let rules = installing_by_itself();
        rules.note_installing("1.0.1", "").unwrap();
        assert!(rules.started("1.0.0"), "still nothing opens by itself");
        assert_eq!(rules.self_update(), None);
        assert!(!rules.may_install_by_itself("1.0.1", false));
    }

    #[test]
    fn a_start_long_after_the_installer_opens_the_window() {
        let rules = rules();
        let update = |minutes| SelfUpdate {
            version: "1.0.1".into(),
            notes: String::new(),
            at: db_now() - TimeDelta::minutes(minutes),
            done: false,
        };
        rules.write(KEY_SELF_UPDATE, &update(11)).unwrap();
        assert!(!rules.started("1.0.1"));
        assert!(rules.self_update().is_some());
        rules.write(KEY_SELF_UPDATE, &update(-5)).unwrap();
        assert!(!rules.started("1.0.1"), "the clock was changed");
    }

    #[test]
    fn a_copy_that_is_not_done_stops_an_update() {
        use crate::services::browse::job_for_test as job;
        assert!(rules().may_install().is_ok());
        for (status, stops) in [
            (TransferStatus::Queued, true),
            (TransferStatus::Preparing, true),
            (TransferStatus::Running, true),
            (TransferStatus::Verifying, true),
            (TransferStatus::WaitingForDevice, true),
            (TransferStatus::Paused, false),
            (TransferStatus::Completed, false),
            (TransferStatus::CompletedWithIssues, false),
            (TransferStatus::Failed, false),
            (TransferStatus::Cancelled, false),
        ] {
            let rules = rules();
            let jobs = TransferJobRepository::new(&rules.db);
            jobs.insert(job(r"D:\Games", status)).unwrap();
            let code = rules.may_install().err().map(|e| e.code);
            assert_eq!(
                code,
                stops.then_some(codes::UPDATE_WHILE_COPYING),
                "{status:?}"
            );
        }
    }
}
