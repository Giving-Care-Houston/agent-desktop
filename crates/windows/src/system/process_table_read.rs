//! The pure part of reading the ToolHelp process table: how one pass ends and
//! when a pass is read again.

/// `ERROR_NO_MORE_FILES`: the code `Process32FirstW` and `Process32NextW` set
/// when the table has no further row. It is the only code that ends a pass
/// normally.
pub(crate) const ERROR_NO_MORE_FILES: u32 = 18;

/// `ERROR_BAD_LENGTH`: the code ToolHelp reports when a process exits while
/// the table is read. The documented answer is to read the table again.
pub(crate) const ERROR_BAD_LENGTH: u32 = 24;

/// How many passes one read makes before it gives up.
pub(crate) const READ_ATTEMPTS: usize = 4;

/// What the ToolHelp walk reported at one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadEvent {
    Row,
    End(u32),
}

/// Where one pass over the table stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadState {
    Reading,
    Complete,
    Truncated(u32),
}

impl ReadState {
    pub(crate) fn advance(self, event: ReadEvent) -> Self {
        match (self, event) {
            (Self::Reading, ReadEvent::Row) => Self::Reading,
            (Self::Reading, ReadEvent::End(ERROR_NO_MORE_FILES)) => Self::Complete,
            (Self::Reading, ReadEvent::End(code)) => Self::Truncated(code),
            (ended, _) => ended,
        }
    }
}

/// How one pass ended. A failed snapshot call never reaches the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PassEnd {
    Complete,
    Truncated(u32),
    SnapshotFailed(u32),
}

/// Whether a pass that ended this way is worth reading again.
pub(crate) fn is_retryable(end: PassEnd) -> bool {
    match end {
        PassEnd::Complete => false,
        PassEnd::Truncated(_) => true,
        PassEnd::SnapshotFailed(code) => code == ERROR_BAD_LENGTH,
    }
}

/// The verdict of a whole read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadVerdict<T> {
    Table(T),
    Failed { end: PassEnd, attempts: usize },
}

/// Reads passes until one is complete, a pass fails in a way a retry cannot
/// fix, or the attempts run out. A truncated table is never a result.
pub(crate) fn read_until_complete<T>(mut pass: impl FnMut() -> (PassEnd, T)) -> ReadVerdict<T> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        let (end, table) = pass();
        if end == PassEnd::Complete {
            return ReadVerdict::Table(table);
        }
        if !is_retryable(end) || attempts == READ_ATTEMPTS {
            return ReadVerdict::Failed { end, attempts };
        }
    }
}

#[cfg(test)]
#[path = "process_table_read_tests.rs"]
mod tests;
