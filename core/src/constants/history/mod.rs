//! Limits of the history (copyhare-docs: core/services/history/history.md).

/// Longest search text, in characters.
pub const SEARCH_MAX_LENGTH: usize = 200;
/// Problems written into a saved Markdown report; the rest are counted. JSON has them all.
pub const REPORT_FILE_ISSUES_MAX: usize = 1_000;
