//! What each setting may be (copyhare-docs: core/services/settings/settings.md).

/// Speed limits for new copies, in bytes per second; 0 for none.
pub const SPEED_LIMITS: &[u64] = &[0, 1_000_000, 5_000_000, 10_000_000, 20_000_000];
/// How long copies stay in history; 0 for always.
pub const HISTORY_DAYS: &[u32] = &[0, 365, 90, 30];
