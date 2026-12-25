//! The transfer engines: pure planning and the parts that move bytes (copyhare-docs: core/engines/transfers/README.md).

pub mod bottleneck_detector;
pub mod device_scanner;
pub mod lane_runner;
pub mod lane_work;
pub mod local_copier;
pub mod move_checker;
pub mod planner;
pub mod pull_lane;
pub mod scanner;
pub mod silence;
pub mod speed_gate;
pub mod tar_reader;
pub mod tar_writer;
pub mod time_estimate;
pub mod time_left;
pub mod verifier;
pub mod what_fits;
pub mod windows_names;
