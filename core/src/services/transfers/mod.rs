//! Transfers: the queue, plans, and runs (copyhare-docs: core/services/transfers/transfers.md).

mod library_presets;
mod run_lanes;
mod run_stops;
mod run_totals;
mod side_by_side;
mod speed_choices;
mod transfer_planning;
mod transfer_run;
mod transfer_service;
mod transfer_sides;
mod transfer_starts;

pub(crate) use transfer_planning::top_name;
pub use transfer_service::{
    EVENT_TRANSFER_PROGRESS, EVENT_TRANSFER_QUEUE, EVENT_TRANSFER_STATUS, TransferService,
};
