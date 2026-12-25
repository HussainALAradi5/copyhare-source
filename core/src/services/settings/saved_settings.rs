//! The settings as `app_meta` keeps them: one text value for each key, checked on the way in and out
//! (copyhare-docs: core/services/settings/settings.md).

use crate::constants::settings::{HISTORY_DAYS, SPEED_LIMITS};
use crate::constants::transfers::{COPIES_PER_DEVICE, LANES_MAX};
use crate::dtos::settings::{DeviceReturn, Settings, ShowCopiesIn};
use crate::enums::transfers::VerifyMode;
use crate::errors::{AppError, AppResult, codes};
use crate::repositories::common::{Database, MetaRepository};

/// The settings [`Settings`] holds, by the name the UI uses.
const NAMES: &[&str] = &[
    "showCopiesIn",
    "whenDeviceReturns",
    "keepAwake",
    "photoMode",
    "speedLimit",
    "historyDays",
    "showEmulators",
    "verifyMode",
    "copiesAtOnce",
    "lanes",
    "lookForUpdates",
    "installUpdates",
];

fn key_of(name: &str) -> String {
    format!("settings.{name}")
}

/// Every setting. A missing, broken, or not allowed value counts as the default and is left as it is.
pub fn read_settings(db: &Database) -> AppResult<Settings> {
    let meta = MetaRepository::new(db);
    let mut settings = Settings::default();
    for name in NAMES {
        if let Some(value) = meta.get(&key_of(name))?
            && let Err(error) = settings.set(name, &value)
        {
            tracing::warn!(%error, "setting not usable; its default counts");
        }
    }
    Ok(settings)
}

/// For work that must not stop because the settings cannot be read.
pub fn settings_or_default(db: &Database) -> Settings {
    read_settings(db).unwrap_or_else(|error| {
        tracing::warn!(%error, "settings not read; the defaults count");
        Settings::default()
    })
}

/// Checks and saves one setting.
pub(super) fn save_setting(db: &Database, name: &str, value: &str) -> AppResult<()> {
    Settings::default().set(name, value)?;
    MetaRepository::new(db).set(&key_of(name), Some(value))
}

/// Removes every setting of [`NAMES`], all or none.
pub(super) fn remove_settings(db: &Database) -> AppResult<()> {
    let keys: Vec<String> = NAMES.iter().map(|name| key_of(name)).collect();
    MetaRepository::new(db).remove_all(&keys)
}

impl Settings {
    /// Takes over the text of one setting, or says why not.
    fn set(&mut self, name: &str, value: &str) -> AppResult<()> {
        let taken = match name {
            "showCopiesIn" => match value {
                "smallWindow" => put(&mut self.show_copies_in, Some(ShowCopiesIn::SmallWindow)),
                "both" => put(&mut self.show_copies_in, Some(ShowCopiesIn::Both)),
                "mainWindow" => put(&mut self.show_copies_in, Some(ShowCopiesIn::MainWindow)),
                _ => false,
            },
            "whenDeviceReturns" => match value {
                "resume" => put(&mut self.when_device_returns, Some(DeviceReturn::Resume)),
                "ask" => put(&mut self.when_device_returns, Some(DeviceReturn::Ask)),
                _ => false,
            },
            "keepAwake" => put(&mut self.keep_awake, value.parse().ok()),
            "photoMode" => put(&mut self.photo_mode, value.parse().ok()),
            "speedLimit" => put(&mut self.speed_limit, one_of(value, SPEED_LIMITS)),
            "historyDays" => put(&mut self.history_days, one_of(value, HISTORY_DAYS)),
            "showEmulators" => put(&mut self.show_emulators, value.parse().ok()),
            "verifyMode" => put(&mut self.verify_mode, VerifyMode::parse(value)),
            "copiesAtOnce" => {
                let copies = value.parse().ok();
                put(
                    &mut self.copies_at_once,
                    copies.filter(|n| (1..=COPIES_PER_DEVICE).contains(n)),
                )
            }
            "lanes" => {
                let lanes = value.parse().ok();
                put(
                    &mut self.lanes,
                    lanes.filter(|n| (1..=LANES_MAX).contains(n)),
                )
            }
            "lookForUpdates" => put(&mut self.look_for_updates, value.parse().ok()),
            "installUpdates" => put(&mut self.install_updates, value.parse().ok()),
            _ => {
                return Err(AppError::new(
                    codes::SETTING_UNKNOWN,
                    format!("There is no setting {name}"),
                ));
            }
        };
        if taken {
            return Ok(());
        }
        Err(AppError::new(
            codes::SETTING_INVALID,
            format!("{name} cannot be \"{value}\""),
        ))
    }
}

fn put<T>(place: &mut T, value: Option<T>) -> bool {
    value.map(|value| *place = value).is_some()
}

fn one_of<T: std::str::FromStr + PartialEq + Copy>(value: &str, allowed: &[T]) -> Option<T> {
    value.parse().ok().filter(|v| allowed.contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setting_is_saved_and_read_again() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(read_settings(&db).unwrap(), Settings::default());
        let changes = [
            ("showCopiesIn", "both"),
            ("whenDeviceReturns", "ask"),
            ("keepAwake", "false"),
            ("photoMode", "false"),
            ("speedLimit", "20000000"),
            ("historyDays", "90"),
            ("showEmulators", "true"),
            ("verifyMode", "hash"),
            ("copiesAtOnce", "1"),
            ("lanes", "8"),
            ("lookForUpdates", "false"),
            ("installUpdates", "true"),
        ];
        assert_eq!(changes.len(), NAMES.len());
        for (name, value) in changes {
            save_setting(&db, name, value).unwrap();
        }
        let changed = Settings {
            show_copies_in: ShowCopiesIn::Both,
            when_device_returns: DeviceReturn::Ask,
            keep_awake: false,
            photo_mode: false,
            speed_limit: 20_000_000,
            history_days: 90,
            show_emulators: true,
            verify_mode: VerifyMode::Hash,
            copies_at_once: 1,
            lanes: 8,
            look_for_updates: false,
            install_updates: true,
        };
        assert_eq!(read_settings(&db).unwrap(), changed);
        remove_settings(&db).unwrap();
        assert_eq!(read_settings(&db).unwrap(), Settings::default());
    }

    #[test]
    fn unknown_names_and_values_are_refused() {
        let db = Database::open_in_memory().unwrap();
        let code = |name, value| save_setting(&db, name, value).unwrap_err().code;
        assert_eq!(code("adbPath", "C:\\x.exe"), codes::SETTING_UNKNOWN);
        for (name, value) in [
            ("showCopiesIn", "tray"),
            ("whenDeviceReturns", "later"),
            ("keepAwake", "yes"),
            ("photoMode", "1"),
            ("speedLimit", "3"),
            ("speedLimit", "-1"),
            ("historyDays", "7"),
            ("verifyMode", ""),
            ("copiesAtOnce", "0"),
            ("copiesAtOnce", "4"),
            ("lanes", "9"),
        ] {
            assert_eq!(code(name, value), codes::SETTING_INVALID, "{name}={value}");
        }
        assert_eq!(read_settings(&db).unwrap(), Settings::default());
    }

    #[test]
    fn a_broken_saved_value_counts_as_the_default_and_stays() {
        let db = Database::open_in_memory().unwrap();
        let meta = MetaRepository::new(&db);
        meta.set("settings.lanes", Some("many")).unwrap();
        meta.set("settings.verifyMode", Some("hash")).unwrap();
        let settings = read_settings(&db).unwrap();
        assert_eq!(settings.lanes, Settings::default().lanes);
        assert_eq!(settings.verify_mode, VerifyMode::Hash);
        let kept = meta.get("settings.lanes").unwrap();
        assert_eq!(kept.as_deref(), Some("many"));
    }

    #[test]
    fn a_database_that_cannot_be_read_gives_the_defaults() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|c| Ok(c.execute_batch("DROP TABLE app_meta")?))
            .unwrap();
        assert!(read_settings(&db).is_err());
        assert_eq!(settings_or_default(&db), Settings::default());
    }
}
