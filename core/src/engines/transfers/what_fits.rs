//! What a copy that is too big consists of, and which parts fit
//! (copyhare-docs: core/engines/transfers/what-fits.md).

use crate::models::transfers::{FitItem, WhatFits};
use std::collections::{HashMap, HashSet};

/// Items the user can choose from; smaller ones beyond that are always copied.
const LISTED_ITEMS: usize = 10_000;

/// A file or new folder and the space it takes on the target.
#[derive(Debug, Clone, Copy)]
pub struct Need<'a> {
    pub path: &'a str,
    pub bytes: u64,
    pub is_folder: bool,
    pub can_store: bool,
}

/// Bytes a file of `size` takes on a target that gives space in blocks.
pub fn size_on_target(size: u64, block_bytes: u64) -> u64 {
    size.div_ceil(block_bytes.max(1))
        .saturating_mul(block_bytes.max(1))
}

/// Groups `needs` by top item and proposes the most items that fit into `room_bytes`.
pub fn what_fits(needs: &[Need], room_bytes: u64) -> WhatFits {
    let depth = item_depth(needs);
    let mut items: HashMap<&str, FitItem> = HashMap::new();
    let mut refused: HashSet<&str> = HashSet::new();
    let mut fit = WhatFits {
        room_bytes,
        ..WhatFits::default()
    };
    for need in needs {
        let Some(path) = item_path(need, depth) else {
            // The folders around the items are needed whatever is chosen.
            fit.other_bytes += need.bytes;
            continue;
        };
        let item = items.entry(path).or_insert_with(|| FitItem {
            path: path.to_string(),
            bytes: 0,
            files: 0,
            is_folder: false,
            can_store: true,
            fits: false,
        });
        item.is_folder |= need.is_folder || need.path.len() > path.len();
        if need.can_store {
            item.bytes += need.bytes;
            item.files += u64::from(!need.is_folder);
        } else {
            refused.insert(path);
        }
    }
    // Only folders would arrive of such an item.
    for path in refused {
        if let Some(item) = items.get_mut(path).filter(|i| i.files == 0) {
            item.can_store = false;
        }
    }
    let mut list: Vec<FitItem> = items.into_values().collect();
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    for item in list.drain(LISTED_ITEMS.min(list.len())..) {
        fit.other_items += 1;
        fit.other_bytes += item.bytes;
    }
    if let Some(mut left) = room_bytes.checked_sub(fit.other_bytes) {
        for item in list.iter_mut().rev().filter(|i| i.can_store) {
            let Some(rest) = left.checked_sub(item.bytes) else {
                break;
            };
            left = rest;
            item.fits = true;
        }
    }
    fit.items = list;
    fit
}

/// One level below each source; below a folder that holds everything, the first level with a choice.
fn item_depth(needs: &[Need]) -> usize {
    let mut files = needs.iter().filter(|n| !n.is_folder);
    let Some(first) = files.next() else {
        return 2;
    };
    let mut shared: Vec<&str> = first.path.split('/').collect();
    shared.pop();
    for file in files {
        let same = file
            .path
            .split('/')
            .zip(&shared)
            .take_while(|(a, b)| a == *b)
            .count();
        shared.truncate(same);
        if shared.is_empty() {
            return 2;
        }
    }
    (shared.len() + 1).max(2)
}

/// The first `depth` parts of a path; `None` for a folder above that.
fn item_path<'a>(need: &Need<'a>, depth: usize) -> Option<&'a str> {
    match need.path.match_indices('/').nth(depth - 1) {
        Some((end, _)) => Some(&need.path[..end]),
        None if need.is_folder && need.path.matches('/').count() + 1 < depth => None,
        None => Some(need.path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, bytes: u64) -> Need<'_> {
        Need {
            path,
            bytes,
            is_folder: false,
            can_store: true,
        }
    }

    fn folder(path: &str) -> Need<'_> {
        Need {
            is_folder: true,
            ..file(path, 4)
        }
    }

    fn chosen(fit: &WhatFits) -> Vec<&str> {
        fit.items
            .iter()
            .filter(|i| i.fits)
            .map(|i| i.path.as_str())
            .collect()
    }

    #[test]
    fn rounds_up_to_whole_blocks() {
        assert_eq!(size_on_target(0, 4096), 0);
        assert_eq!(size_on_target(1, 4096), 4096);
        assert_eq!(size_on_target(4096, 4096), 4096);
        assert_eq!(size_on_target(4097, 131_072), 131_072);
        assert_eq!(size_on_target(7, 0), 7);
    }

    #[test]
    fn proposes_the_most_items_up_to_the_last_byte() {
        let needs = [
            folder("mods"),
            file("mods/a/1", 40),
            file("mods/a/2", 20),
            file("mods/b.zip", 30),
            file("mods/c.zip", 10),
        ];
        let fit = what_fits(&needs, 44);
        assert_eq!(chosen(&fit), ["mods/b.zip", "mods/c.zip"]);
        assert_eq!(chosen(&what_fits(&needs, 43)), ["mods/c.zip"]);
        assert_eq!(
            (fit.items[0].path.as_str(), fit.items[0].files),
            ("mods/a", 2)
        );
        assert!(fit.items[0].is_folder && !fit.items[1].is_folder);
        assert_eq!(fit.other_bytes, 4, "the folder around them");
    }

    #[test]
    fn an_item_bigger_than_everything_free_is_left_out() {
        let fit = what_fits(&[file("a/big", 900), file("a/small", 1)], 100);
        assert_eq!(chosen(&fit), ["a/small"]);
        assert!(chosen(&what_fits(&[file("one.iso", 900)], 100)).is_empty());
    }

    #[test]
    fn goes_down_to_the_first_level_with_a_choice() {
        let paths = |needs: &[Need]| {
            let mut paths: Vec<String> = what_fits(needs, 0)
                .items
                .into_iter()
                .map(|i| i.path)
                .collect();
            paths.sort();
            paths
        };
        let wrapped = [file("game/content/a/1", 1), file("game/content/b/1", 1)];
        assert_eq!(paths(&wrapped), ["game/content/a", "game/content/b"]);
        // Two sources: one level below each, and a single file stands for itself.
        let two = [
            file("x/a/1", 1),
            file("x/b/1", 1),
            file("y/c/1", 1),
            file("z.iso", 1),
        ];
        assert_eq!(paths(&two), ["x/a", "x/b", "y/c", "z.iso"]);
    }

    #[test]
    fn what_the_target_cannot_store_is_never_proposed() {
        let huge = |path| Need {
            can_store: false,
            ..file(path, 5000)
        };
        let fit = what_fits(
            &[
                folder("d"),
                huge("d/a.iso"),
                folder("d/b"),
                huge("d/b/b.iso"),
                file("d/c", 1),
            ],
            100,
        );
        assert_eq!(chosen(&fit), ["d/c"]);
        assert_eq!(fit.items.iter().filter(|i| !i.can_store).count(), 2);
    }

    #[test]
    fn many_items_stay_quick_and_the_smallest_are_always_copied() {
        let paths: Vec<String> = (0..150_000).map(|i| format!("p/{i}.jpg")).collect();
        let needs: Vec<Need> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| file(path, 1 + i as u64))
            .collect();
        let started = std::time::Instant::now();
        let fit = what_fits(&needs, u64::MAX);
        assert!(started.elapsed().as_secs() < 5);
        assert_eq!((fit.items.len(), fit.other_items), (LISTED_ITEMS, 140_000));
        assert_eq!(fit.items[0].path, "p/149999.jpg");
    }
}
