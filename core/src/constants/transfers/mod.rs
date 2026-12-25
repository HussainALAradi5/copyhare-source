//! Transfer limits and defaults (copyhare-docs: core/constants/transfers/transfer-constants.md).
//! What the user can change is in the settings; these are the defaults and the fixed limits.

use std::time::Duration;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

// Lanes and planning
pub const LANES_DEFAULT: u32 = 3;
pub const LANES_MAX: u32 = 8;
/// Transfers that run at once with the same device; the others wait their turn.
pub const COPIES_PER_DEVICE: usize = 3;
/// Lanes of a transfer that starts while another runs on its device.
pub const SHARED_LANES: u32 = 1;
/// Share of the transfer that goes first, against 1 for each other one. With 4 the cable was partly idle:
/// one stream to the AYN Thor ends near 30 MB/s, two together reach 42.
pub const FIRST_WEIGHT: u64 = 3;
/// Lowest speed limit, in bytes per second.
pub const SPEED_LIMIT_MIN: u64 = 1_000_000;
/// What a stream sends between two questions at the speed gate.
pub const GATE_PIECE_BYTES: usize = 256 * 1024;
/// How far a transfer may run ahead of the others.
pub const GATE_LEAD_BYTES: u64 = 8 * MB;
/// A transfer whose write or read hangs this long is not waited for any more.
pub const GATE_STUCK: Duration = Duration::from_secs(5);
/// How often one that waits looks again by itself, also for a stop.
pub const GATE_LOOK_AGAIN: Duration = Duration::from_millis(50);
/// A transfer that asked for nothing this long is not waited for; also how often it is judged anew whether
/// a transfer could use more.
pub const GATE_ACTIVE: Duration = Duration::from_millis(250);
/// What a limited transfer may catch up after a pause of its own.
pub const GATE_BURST: Duration = Duration::from_millis(100);
/// Below this many files a plan uses one lane.
pub const SINGLE_LANE_FILE_THRESHOLD: usize = 2_000;
/// Cost added per file when balancing lanes, so many small files weigh like their real time on the device.
pub const PER_FILE_COST_BYTES: u64 = 96 * 1024;
/// Less work than this left in a lane is not shared: opening a stream would cost more than it saves.
pub const TAKE_OVER_MIN_BYTES: u64 = 16 * MB;
/// Earlier copies a time estimate looks at.
pub const ESTIMATE_COPIES: u32 = 20;
/// How many times larger or smaller the files of an earlier copy may be, on average, for a time estimate.
pub const ESTIMATE_ALIKE: f64 = 4.0;
/// Shorter copies say little about the speed.
pub const ESTIMATE_MIN_TIME: Duration = Duration::from_secs(3);
/// How much of a running copy corrects its time left at once.
pub const TIME_LEFT_STEP: Duration = Duration::from_secs(1);
/// What a file or a byte costs is known after this long.
pub const TIME_LEFT_KNOWN_AFTER: Duration = Duration::from_secs(3);
/// No time left is told while more than this share of it is a guess.
pub const TIME_LEFT_UNKNOWN_SHARE: f64 = 0.3;
pub const PLAN_TTL: Duration = Duration::from_secs(10 * 60);

/// Free space kept back on the target.
pub const SPACE_MARGIN_BYTES: u64 = 256 * MB;
pub const FAT32_MAX_FILE_BYTES: u64 = 4 * GB - 1;

// Reading and buffering
pub const READERS_PER_LANE: usize = 16;
pub const READ_AHEAD_BYTES: u64 = 192 * MB;
pub const READ_AHEAD_FILES: usize = 4_096;
/// Files over this are streamed by the writer from disk, never buffered.
pub const BIG_FILE_BYTES: u64 = 32 * MB;
/// Files over this go to a USB stick or SD card one after the other, after the smaller ones.
pub const STICK_BIG_FILE_BYTES: u64 = MB / 2;
/// Those files are written in blocks of this size.
pub const STICK_BLOCK_BYTES: usize = 4 * MB as usize;
/// Whole sectors on every drive: 512 or 4,096 bytes.
pub const BLOCK_ALIGNMENT: usize = 4_096;
/// Files over this are counted piece by piece while they are on their way.
pub const TOLD_FILE_BYTES: u64 = MB;
/// Write buffer into each stream and chunk size for streamed files.
pub const STREAM_BUFFER_BYTES: usize = 4 * MB as usize;
/// Parallel file writers on the PC for one lane from a device.
pub const TAR_READER_WRITERS: usize = 8;
/// Ending of a file on the PC that is not whole yet.
pub const PART_FILE_SUFFIX: &str = ".hdpart";

// Retries and resume
pub const LOCKED_FILE_RETRIES: u32 = 3;
pub const LOCKED_FILE_RETRY_DELAY: Duration = Duration::from_millis(500);
pub const STREAM_RETRY_LIMIT: u32 = 2;
pub const VERIFY_RETRY_LIMIT: u32 = 1;
/// Wait after a device returns before re-planning.
pub const RECONNECT_RESUME_DELAY: Duration = Duration::from_secs(1);
/// A lane whose device tar sends nothing back this long after the end of the archive counts as failed.
pub const STREAM_STALL_TIMEOUT: Duration = Duration::from_secs(120);

/// Copies to a device with fewer files do not switch it to photo mode.
pub const PHOTO_MODE_MIN_FILES: usize = 1_000;
/// How long a device may be gone while it switches; the AYN Thor takes 1.6 to 1.9 s.
pub const PHOTO_MODE_WAIT: Duration = Duration::from_secs(15);
/// A device that is not gone and not in the new mode after this long does not switch.
pub const PHOTO_MODE_SETTLE: Duration = Duration::from_secs(3);
/// Wait after the last job before the old mode is put back.
pub const PHOTO_MODE_LINGER: Duration = Duration::from_secs(10);
/// How often one job may switch the device, so it does not fight a user who changes the mode.
pub const PHOTO_MODE_PER_JOB: u32 = 3;
/// How long one question about the mode may take.
pub const PHOTO_MODE_ANSWER_TIME: Duration = Duration::from_secs(3);

/// A sign of life for the script that watches over the device's USB connection.
pub const USB_WATCHER_BEAT: Duration = Duration::from_secs(5);
/// After this many missing signs the script starts the USB connection anew.
pub const USB_WATCHER_MISSED_BEATS: u32 = 6;

/// A run in which no byte moves this long asks the device whether it is still there.
pub const SILENT_AFTER: Duration = Duration::from_secs(8);
/// How long the device may take to answer that.
pub const SILENT_ANSWER_TIME: Duration = Duration::from_secs(6);
/// Questions in a row without an answer until the run stops waiting.
pub const SILENT_QUESTIONS: u32 = 2;
/// How often a device that stopped answering is asked again.
pub const SILENT_ASK_AGAIN: Duration = Duration::from_secs(3);

// Pause
/// How long the files on their way may take to end when the app quits, before they are cut off.
pub const PAUSE_ALL_WAIT: Duration = Duration::from_secs(5);
/// How long lanes get to stop after that.
pub const PAUSE_ALL_CUT_WAIT: Duration = Duration::from_secs(1);

// Move
pub const MOVE_BATCH_FILES: usize = 2_000;
pub const MOVE_BATCH_BYTES: u64 = GB;

// Tar format
pub const TAR_BLOCK_BYTES: usize = 512;
pub const USTAR_NAME_MAX: usize = 100;
pub const USTAR_PREFIX_MAX: usize = 155;
pub const TAR_OCTAL_SIZE_MAX: u64 = 8 * GB - 1;

// Progress and bottleneck
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
pub const COUNTERS_SAVE_INTERVAL: Duration = Duration::from_secs(2);
pub const BOTTLENECK_WINDOW: Duration = Duration::from_secs(5);
/// Share of wait time (percent) one side must have to be named.
pub const BOTTLENECK_SHARE: u32 = 60;
/// Speed window for the current speed and files per second.
pub const SPEED_WINDOW: Duration = Duration::from_secs(5);
/// Most points of a speed graph.
pub const SPEED_SAMPLES_MAX: usize = 600;
/// How often what a run measured is saved while it runs.
pub const RUN_SAVE_INTERVAL: Duration = Duration::from_secs(10);
/// Most issues kept in a report; the rest are counted.
pub const REPORT_ISSUES_MAX: usize = 10_000;
/// Preset labels: 1 to 40 characters.
pub const PRESET_LABEL_MAX_LENGTH: usize = 40;
