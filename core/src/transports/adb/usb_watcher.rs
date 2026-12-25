//! A small script on the device that starts its USB connection anew when CopyHare has been silent
//! (copyhare-docs: core/transports/adb/usb-watcher.md). It outlives the ADB connection.

use super::AdbRunner;
use crate::constants::transfers::{USB_WATCHER_BEAT, USB_WATCHER_MISSED_BEATS};
use crate::enums::devices::connection::UsbMode;
use crate::errors::{AppError, AppResult, codes};
use std::time::Duration;

/// Holds `<token> <beat>`. Removed, or with another token, the script ends without doing anything.
const FILE: &str = "/data/local/tmp/copyhare-watcher";

const ANSWER_TIME: Duration = Duration::from_secs(4);

/// Starts the script. When the signs of life stop and the device is still in the mode `now`, it sets `before`.
fn start_command(token: &str, now: UsbMode, before: UsbMode) -> String {
    let set = |mode: UsbMode| format!("svc usb setFunctions {}", mode.word());
    // Setting the mode a device is in changes nothing, so that mode is left first.
    let renew = if before == now {
        let other = match now {
            UsbMode::NoData => UsbMode::FileTransfer,
            _ => UsbMode::NoData,
        };
        format!("{}; sleep 3; {}", set(other), set(before))
    } else {
        set(before)
    };
    let mode = now.word();
    let (beat, missed) = (USB_WATCHER_BEAT.as_secs(), USB_WATCHER_MISSED_BEATS);
    let script = format!(
        "echo {token} 0 > {FILE}; last=; missed=0; \
         while sleep {beat}; do \
         now=$(cat {FILE} 2>/dev/null); \
         case \"$now\" in \"{token} \"*) ;; *) exit;; esac; \
         if [ \"$now\" = \"$last\" ]; then missed=$((missed+1)); else missed=0; last=$now; fi; \
         if [ $missed -ge {missed} ]; then \
         rm -f {FILE}; \
         [ \"$(svc usb getFunctions 2>&1)\" = \"{mode}\" ] || exit; \
         log -t CopyHare \"no sign of life, USB starts anew\"; \
         {renew}; exit; \
         fi; done"
    );
    // The device ends what a closing connection leaves behind, so this waits until the script says it is on
    // its own; the status is that of the last question.
    format!(
        "(setsid sh -c '{script}' >/dev/null 2>&1 </dev/null &); \
         for i in 1 2 3 4 5 6 7 8 9 10; do sleep 0.1; grep -q '{token} ' {FILE} 2>/dev/null && break; done; \
         grep -q '{token} ' {FILE}"
    )
}

/// The sign of life. The file is replaced at once, so the script never reads half of it.
fn beat_command(token: &str, beat: u64) -> String {
    format!(
        "case \"$(cat {FILE} 2>/dev/null)\" in \"{token} \"*) \
         echo watching; echo '{token} {beat}' > {FILE}.new && mv {FILE}.new {FILE};; esac"
    )
}

impl AdbRunner {
    pub fn start_usb_watcher(
        &self,
        serial: &str,
        token: &str,
        now: UsbMode,
        before: UsbMode,
    ) -> AppResult<()> {
        let (answer, status) =
            self.shell_now(serial, &start_command(token, now, before), ANSWER_TIME)?;
        if status != Some(0) {
            return Err(AppError::new(
                codes::ADB_COMMAND_FAILED,
                format!("the script did not start: {answer}"),
            ));
        }
        Ok(())
    }

    /// Gives the sign of life; false when the script is not there any more.
    pub fn beat_usb_watcher(&self, serial: &str, token: &str, beat: u64) -> AppResult<bool> {
        let (answer, _) = self.shell_now(serial, &beat_command(token, beat), ANSWER_TIME)?;
        Ok(answer.contains("watching"))
    }

    pub fn stop_usb_watcher(&self, serial: &str) -> AppResult<()> {
        self.shell_now(serial, &format!("rm -f {FILE}"), ANSWER_TIME)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_sets_the_mode_from_before() {
        use UsbMode::{FileTransfer, NoData, Photo};
        for (now, before, is, renew) in [
            (Photo, FileTransfer, "ptp", "svc usb setFunctions mtp; exit"),
            (Photo, NoData, "ptp", "svc usb setFunctions ; exit"),
            (
                Photo,
                Photo,
                "ptp",
                "svc usb setFunctions ; sleep 3; svc usb setFunctions ptp; exit",
            ),
            (
                FileTransfer,
                FileTransfer,
                "mtp",
                "svc usb setFunctions ; sleep 3; svc usb setFunctions mtp; exit",
            ),
            (
                NoData,
                NoData,
                "",
                "svc usb setFunctions mtp; sleep 3; svc usb setFunctions ; exit",
            ),
        ] {
            let command = start_command("t1", now, before);
            assert!(command.contains(&format!("; {renew}")), "{command}");
            assert!(
                command.contains(&format!("= \"{is}\" ] || exit")),
                "{command}"
            );
            // The script itself is in single quotes: only those around it and around two questions.
            assert_eq!(command.matches('\'').count(), 6);
        }
    }

    #[test]
    fn a_sign_of_life_belongs_to_one_script() {
        let command = beat_command("t1", 7);
        assert!(command.contains("\"t1 \"*)") && command.contains("'t1 7'"));
        assert!(command.contains(".new && mv "));
    }
}
