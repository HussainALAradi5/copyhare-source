//! Reads what Explorer and its copy windows say, and decides whether a paste is CopyHare's
//! (copyhare-docs: core/integrations/windows/explorer-paste.md). Plain text in, an answer out; no Windows calls.

use super::copy_windows::DriveCopy;
use super::explorer_paste::{PasteHandler, PasteRequest};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// The last part of a Windows path.
pub(super) fn file_name(path: &str) -> &str {
    path.trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .unwrap_or(path)
}

/// `AYN Thor\Internal shared storage\Library` out of `To 'AYN Thor\...\Library'`, in any language.
pub(super) fn quoted(label: &str) -> Option<&str> {
    between_quotes(label).filter(|text| text.contains('\\'))
}

fn between_quotes(label: &str) -> Option<&str> {
    let start = label.find(['\'', '"', '‘', '“', '«', '„'])?;
    let end = label.rfind(['\'', '"', '’', '”', '»', '“'])?;
    let after = start + label[start..].chars().next()?.len_utf8();
    Some(label.get(after..end)?.trim())
}

/// The copied item a Windows copy window works on, when it copies into `folder`: the first name below the
/// folder, or for single files the name in the window's heading.
pub(super) fn copied_item<'a>(target: &'a str, folder: &str, heading: &'a str) -> Option<&'a str> {
    let rest = target.strip_prefix(folder)?;
    let item = match rest.strip_prefix('\\') {
        Some(below) => below.split('\\').next()?,
        None if rest.is_empty() => heading,
        None => return None,
    };
    let item = item.trim();
    (!item.is_empty()).then_some(item)
}

/// The PC folder a copy window names. Only a full path counts: a bare name could be any folder.
pub(super) fn pc_target(target: &str) -> Option<&str> {
    let bytes = target.as_bytes();
    (bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\").then_some(target)
}

/// `Photos` out of `Copying 'Photos\2024\a.jpg'`: the copied item, when the window says it itself.
pub(super) fn item_in_heading(heading: &str) -> Option<&str> {
    let start = heading.find(['\'', '"', '‘', '“', '«', '„']);
    let end = heading.rfind(['\'', '"', '’', '”', '»', '“']);
    let path = match (start, end) {
        (Some(start), Some(end)) if start < end => {
            let after = start + heading[start..].chars().next()?.len_utf8();
            heading.get(after..end)?
        }
        _ => heading,
    };
    let item = path.split('\\').next()?.trim();
    (!item.is_empty()).then_some(item)
}

/// The list of files that holds the copied item: the clipboard for a paste, an Explorer selection for a drop.
/// Nothing when no list holds it, or when two different lists do.
pub(super) fn sources_with(item: &str, lists: &[Vec<String>]) -> Option<usize> {
    let holds = |list: &Vec<String>| {
        list.iter().any(|path| {
            let name = file_name(path);
            // Explorer may hide extensions.
            name.eq_ignore_ascii_case(item)
                || name
                    .rsplit_once('.')
                    .is_some_and(|(stem, _)| stem.eq_ignore_ascii_case(item))
        })
    };
    let sorted = |list: &Vec<String>| {
        let mut list: Vec<String> = list.iter().map(|p| p.to_lowercase()).collect();
        list.sort();
        list
    };
    let found = lists.iter().position(holds)?;
    lists
        .iter()
        .filter(|list| holds(list))
        .all(|list| sorted(list) == sorted(&lists[found]))
        .then_some(found)
}

/// Where a paste on this PC goes: Windows' window names folders only by their last part, so a folder
/// counts only when copied files have just appeared in it and none was there before. `is_new` says nothing for a
/// path that is not there. `lists` are the clipboard and the
/// Explorer selections. Nothing when that fits no pair, or more than one.
pub(super) fn drive_paste(
    copy: &DriveCopy,
    lists: &[Vec<String>],
    folders: &[String],
    label: impl Fn(&str) -> String,
    is_new: impl Fn(&str) -> Option<bool>,
) -> Option<(usize, String)> {
    let same_text = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let mut found: Vec<(usize, &String)> = Vec::new();
    for folder in folders.iter().filter(|f| same_text(&label(f), &copy.to)) {
        for (index, list) in lists.iter().enumerate() {
            let is_source = list
                .first()
                .and_then(|path| path.trim_end_matches('\\').rsplit_once('\\'))
                .is_some_and(|(parent, _)| same_text(&label(parent), &copy.from))
                // Next to the originals Windows gives new names, so nothing here tells whose copy it is.
                && !list.iter().any(|path| is_in(path, folder));
            let arrived = || {
                let there: Vec<bool> = list
                    .iter()
                    .filter_map(|path| {
                        let name = file_name(path);
                        is_new(&format!("{}\\{name}", folder.trim_end_matches('\\')))
                    })
                    .collect();
                // Something older of the same name: Windows asks what to do with it, and waits for the answer.
                !there.is_empty() && (copy.question.is_some() || there.iter().all(|new| *new))
            };
            if is_source && arrived() {
                found.push((index, folder));
            }
        }
    }
    let differ =
        |found: &[(usize, &String)]| found.iter().any(|(i, _)| lists[*i] != lists[found[0].0]);
    if let Some(question) = copy.question.as_deref().filter(|_| differ(&found)) {
        // Copied files and other selected ones can both be there: the question says which it means.
        found.retain(|(index, folder)| {
            let there = lists[*index]
                .iter()
                .map(|path| file_name(path))
                .filter(|name| {
                    is_new(&format!("{}\\{name}", folder.trim_end_matches('\\'))).is_some()
                });
            is_asked_about(question, &there.collect::<Vec<_>>())
        });
    }
    let &(index, folder) = found.first()?;
    found
        .iter()
        .all(|(i, f)| same_text(f, folder) && lists[*i] == lists[index])
        .then(|| (index, folder.clone()))
}

/// Whether the question of Windows is about these files: it names a single one, and counts several.
fn is_asked_about(question: &str, there: &[&str]) -> bool {
    if let Some(name) = between_quotes(question) {
        return there
            .iter()
            .any(|n| n.to_lowercase() == name.to_lowercase());
    }
    let digits: String = question.chars().filter(char::is_ascii_digit).collect();
    digits.parse() == Ok(there.len())
}

/// Whether CopyHare does a paste of this PC, wherever it goes. Windows keeps what it does better: a move inside
/// one drive only changes the folder and copies nothing, it refuses a folder pasted into itself with its own words,
/// and only it knows the real names in the Recycle Bin.
pub fn pastes_on_pc(source: &str, target: &str, same_drive: bool, cut: bool) -> bool {
    let plain = |path: &str| path.trim_end_matches('\\').to_lowercase() + "\\";
    let (from, to) = (plain(source), plain(target));
    !(cut && same_drive) && !to.starts_with(&from) && !from.contains("\\$recycle.bin\\")
}

/// Whether Windows may be moving. Files that were dragged are moved inside one drive, and only an English title
/// says for sure that they are copied. `title` is in small letters.
pub(super) fn moves_perhaps(from_clipboard: bool, cut: bool, title: &str) -> bool {
    cut || !(from_clipboard || title.starts_with("copying"))
}

/// Whether a file or folder lies directly in this folder.
pub fn is_in(path: &str, folder: &str) -> bool {
    path.trim_end_matches('\\')
        .rsplit_once('\\')
        .is_some_and(|(parent, _)| {
            parent.to_lowercase() == folder.trim_end_matches('\\').to_lowercase()
        })
}

/// Asks on another thread, so a slow answer never holds the keyboard for longer than `within`.
pub(super) fn ask(
    handler: &Arc<dyn PasteHandler>,
    request: &PasteRequest,
    within: Duration,
) -> bool {
    let (answer, answered) = mpsc::channel();
    let (handler, request) = (Arc::clone(handler), request.clone());
    thread::spawn(move || answer.send(handler.accepts(&request)).ok());
    answered.recv_timeout(within).unwrap_or(false)
}

/// Waits until a window is gone; false when it is still open after `limit`.
pub(super) fn closes_within(limit: Duration, is_open: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    while is_open() {
        if since.elapsed() > limit {
            return false;
        }
        thread::sleep(Duration::from_millis(30));
    }
    true
}

/// Whether everything of the copied files that is in a folder is new there; `None` while none of them is.
pub fn all_new(copied: &[String], there: impl IntoIterator<Item = (String, bool)>) -> Option<bool> {
    let names: Vec<String> = copied
        .iter()
        .map(|path| file_name(path).to_lowercase())
        .collect();
    there
        .into_iter()
        .filter(|(name, _)| names.contains(&name.to_lowercase()))
        .map(|(_, new)| new)
        .reduce(|all, new| all && new)
}

#[cfg(test)]
mod tests {
    use super::super::explorer_folder::StorageRef;
    use super::super::explorer_paste::PasteRoute;
    use super::*;

    fn list(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    /// Says yes after a while, or never answers because it crashed.
    struct Slow(Duration, bool);
    impl PasteHandler for Slow {
        fn can_paste(&self, _source: &str, _target: &str, _cut: bool) -> bool {
            false
        }
        fn is_ready(&self, _: &str) -> bool {
            true
        }
        fn accepts(&self, _: &PasteRequest) -> bool {
            thread::sleep(self.0);
            assert!(!self.1, "a crash while answering");
            true
        }
        fn start(&self, _: PasteRequest) {}
    }

    #[test]
    fn a_drive_paste_needs_a_file_that_just_arrived() {
        let list = |paths: &[&str]| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let lists = [list(&["C:\\Games\\Island"]), list(&["C:\\Other\\Desert"])];
        let folders = list(&["D:\\Backup", "E:\\", "D:\\old\\backup"]);
        let label = |path: &str| match path {
            "E:\\" => "Stick (E:)".to_string(),
            _ => file_name(path).to_string(),
        };
        let copy = |from: &str, to: &str, question: Option<&str>| DriveCopy {
            title: String::new(),
            from: from.into(),
            to: to.into(),
            question: question.map(str::to_string),
            cancel: None,
        };
        let find = |from: &str, to: &str, made: &[&str]| {
            drive_paste(&copy(from, to, None), &lists, &folders, label, |p| {
                made.contains(&p).then_some(true)
            })
        };
        assert_eq!(
            find("Games", "Backup", &["D:\\Backup\\Island"]),
            Some((0, "D:\\Backup".into()))
        );
        assert_eq!(
            find("Other", "Stick (E:)", &["E:\\Desert"]),
            Some((1, "E:\\".into()))
        );
        // Nothing arrived there: the real target is a folder that is not open.
        assert_eq!(find("Games", "Backup", &[]), None);
        assert_eq!(find("Other", "Backup", &["D:\\Backup\\Island"]), None);
        // One of two copied folders was there before: Windows will ask about it, and only then it is ours.
        let two = [list(&["C:\\Games\\Island", "C:\\Games\\Desert"])];
        let with_old = |old: &'static str, question| {
            drive_paste(
                &copy("Games", "Backup", question),
                &two,
                &folders[..1],
                label,
                move |p| (p == old || p == "D:\\Backup\\Island").then_some(p != old),
            )
        };
        assert!(with_old("", None).is_some());
        assert_eq!(with_old("D:\\Backup\\Desert", None), None);
        assert!(with_old("D:\\Backup\\Desert", Some("\"Desert\" is there")).is_some());
        // Another file of that folder is still selected, and it is there too.
        let selected = [
            list(&["C:\\Games\\Island"]),
            list(&["C:\\Games\\Desert", "C:\\Games\\Sonic"]),
        ];
        let asked = |question| {
            let asks = copy("Games", "Backup", Some(question));
            drive_paste(&asks, &selected, &folders[..1], label, |_| Some(false))
                .map(|found| found.0)
        };
        assert_eq!(asked("There is a file named \"island\""), Some(0));
        assert_eq!(
            asked("The destination has 2 files with the same names"),
            Some(1)
        );
        assert_eq!(
            asked("The destination has 7 files with the same names"),
            None
        );
        // Next to its original: a file made a moment ago is no sign of a copy.
        let same = drive_paste(
            &copy("Games", "Games", None),
            &lists,
            &list(&["C:\\Games"]),
            label,
            |_| Some(true),
        );
        assert_eq!(same, None);
        let both = ["D:\\Backup\\Island", "D:\\old\\backup\\Island"];
        assert_eq!(find("Games", "Backup", &both), None);
    }

    #[test]
    fn a_late_or_crashed_answer_leaves_the_paste_to_windows() {
        let request = PasteRequest {
            route: PasteRoute::ToDevice {
                serial: "aa".into(),
                storage: StorageRef {
                    id: String::new(),
                    capacity: None,
                },
                folders: vec![],
                sources: list(&["D:\\a"]),
            },
            cut: false,
            started_by_windows: false,
            asked: false,
        };
        let answer = |pause: u64, crash: bool, within: u64| {
            let handler: Arc<dyn PasteHandler> =
                Arc::new(Slow(Duration::from_millis(pause), crash));
            ask(&handler, &request, Duration::from_millis(within))
        };
        assert!(answer(0, false, 5000));
        assert!(!answer(1000, false, 50));
        assert!(!answer(0, true, 5000));
    }

    #[test]
    fn a_window_that_stays_open_keeps_its_copy() {
        let since = Instant::now();
        assert!(closes_within(Duration::from_secs(5), || {
            since.elapsed() < Duration::from_millis(100)
        }));
        assert!(!closes_within(Duration::from_millis(100), || true));
    }

    #[test]
    fn reads_the_target_in_any_quotes() {
        assert_eq!(
            quoted("To 'AYN Thor\\Internal shared storage\\hd-paste\\T1'"),
            Some("AYN Thor\\Internal shared storage\\hd-paste\\T1")
        );
        assert_eq!(quoted("Nach „Thor\\It's“"), Some("Thor\\It's"));
        assert_eq!(quoted("To 'Documents'"), None);
        assert_eq!(quoted("Preparing"), None);
    }

    #[test]
    fn reads_a_copy_window_that_writes_to_the_pc() {
        assert_eq!(pc_target("D:\\Photos"), Some("D:\\Photos"));
        for other in ["Documents", "AYN Thor\\Internal", "D:", ""] {
            assert_eq!(pc_target(other), None, "{other}");
        }
        assert_eq!(
            item_in_heading("Copying 'It's here\\sub\\0'"),
            Some("It's here")
        );
        assert_eq!(item_in_heading("Copying “a.jpg”"), Some("a.jpg"));
        assert_eq!(item_in_heading("a.jpg"), Some("a.jpg"));
        assert_eq!(item_in_heading(""), None);
    }

    #[test]
    fn finds_the_copied_item_below_the_folder() {
        let folder = "Thor\\Storage\\Library";
        assert_eq!(
            copied_item("Thor\\Storage\\Library\\Island\\sub", folder, "f1.bin"),
            Some("Island")
        );
        assert_eq!(
            copied_item("Thor\\Storage\\Library", folder, "f1.bin"),
            Some("f1.bin")
        );
        assert_eq!(copied_item("Thor\\Storage\\Library", folder, " "), None);
        // Another folder whose name only starts the same.
        assert_eq!(
            copied_item("Thor\\Storage\\Library2\\Island", folder, "f1.bin"),
            None
        );
    }

    #[test]
    fn takes_the_one_list_with_the_item_and_never_guesses() {
        let clipboard = list(&["D:\\games\\Island", "D:\\games\\Desert.iso"]);
        let dragged = list(&["D:\\other\\Metroid"]);
        let lists = [clipboard.clone(), dragged];
        assert_eq!(sources_with("island", &lists), Some(0));
        assert_eq!(sources_with("Desert", &lists), Some(0));
        assert_eq!(sources_with("Metroid", &lists), Some(1));
        assert_eq!(sources_with("Unknown", &lists), None);
        // Pasted, with the same files still selected.
        let same = [
            clipboard.clone(),
            list(&["D:\\games\\desert.iso", "D:\\games\\island"]),
        ];
        assert_eq!(sources_with("Island", &same), Some(0));
        // One of two copied folders dragged alone: not known which was meant.
        let unclear = [clipboard, list(&["D:\\games\\Island"])];
        assert_eq!(sources_with("Island", &unclear), None);
    }

    #[test]
    fn copied_files_are_a_new_paste_only_when_none_was_there_before() {
        let copied = [r"D:\a\Big.bin".to_string(), r"D:\a\sub".to_string()];
        let there = |names: &[(&str, bool)]| {
            let names: Vec<_> = names.iter().map(|(n, new)| (n.to_string(), *new)).collect();
            all_new(&copied, names)
        };
        assert_eq!(there(&[("other.txt", true)]), None);
        assert_eq!(
            there(&[("big.BIN", true), ("other.txt", false)]),
            Some(true)
        );
        assert_eq!(there(&[("big.bin", true), ("sub", false)]), Some(false));
    }

    #[test]
    fn pastes_go_through_copyhare_in_every_place_but_a_move_inside_one_drive() {
        let mods = r"D:\mods\old car";
        assert!(pastes_on_pc(mods, r"D:\mods\collection", true, false));
        assert!(pastes_on_pc(mods, r"E:\", false, false));
        assert!(pastes_on_pc(mods, r"E:\", false, true));
        assert!(!pastes_on_pc(mods, r"D:\mods\collection", true, true));
        // Next to its original, and into a folder whose name only begins the same.
        assert!(pastes_on_pc(mods, r"D:\mods", true, false));
        assert!(pastes_on_pc(mods, r"D:\mods\old car 2", true, false));
        // Into itself.
        assert!(!pastes_on_pc(mods, r"D:\Mods\Old Car", true, false));
        assert!(!pastes_on_pc(mods, r"D:\mods\old car\sub", true, false));
        assert!(!pastes_on_pc(
            r"D:\$Recycle.Bin\S-1\$R1.txt",
            r"E:\",
            false,
            true
        ));
    }

    #[test]
    fn a_drop_counts_as_a_move_unless_its_title_says_copying() {
        assert!(!moves_perhaps(true, false, "2 elemente werden kopiert"));
        assert!(moves_perhaps(true, true, "2 elemente werden verschoben"));
        assert!(!moves_perhaps(false, false, "copying 2 items"));
        assert!(moves_perhaps(false, false, "2 elemente werden verschoben"));
    }

    #[test]
    fn a_file_is_in_its_own_folder_only() {
        assert!(is_in(r"D:\Mods\a.txt", r"d:\mods"));
        assert!(is_in(r"D:\a.txt", r"D:\"));
        assert!(!is_in(r"D:\mods\sub\a.txt", r"D:\mods"));
    }
}
