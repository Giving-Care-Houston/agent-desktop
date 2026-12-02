use agent_desktop_core::{AdapterError, ProcessId};

use super::process_identity;
use super::process_table_read::{PassEnd, ReadVerdict, read_until_complete};
#[cfg(target_os = "windows")]
use super::process_table_read::{ReadEvent, ReadState};

/// A process table row: the pid, its parent and its image name.
///
/// `list_apps` joins the window inventory's owning processes with this table
/// so the two inventories corroborate each other on `process_instance`.
#[derive(Debug, Clone)]
pub(crate) struct ProcessRow {
    pub(crate) pid: ProcessId,
    pub(crate) parent: ProcessId,
    pub(crate) name: String,
}

/// Reads every running process's row from the ToolHelp table.
///
/// A pass that ends on anything but `ERROR_NO_MORE_FILES` is a truncated
/// table, and a truncated table is never returned: it is read again, and a
/// read that never completes is an error that names the Win32 code.
pub(crate) fn process_snapshot() -> Result<Vec<ProcessRow>, AdapterError> {
    match read_until_complete(read_pass) {
        ReadVerdict::Table(rows) => Ok(rows),
        ReadVerdict::Failed { end, attempts } => Err(AdapterError::internal(format!(
            "The process table could not be read completely: {} after {attempts} attempts",
            describe(end)
        ))),
    }
}

fn describe(end: PassEnd) -> String {
    match end {
        PassEnd::Complete => "complete".to_string(),
        PassEnd::Truncated(code) => format!("the walk stopped on Win32 error {code}"),
        PassEnd::SnapshotFailed(code) => {
            format!("CreateToolhelp32Snapshot failed with Win32 error {code}")
        }
    }
}

/// The image name of the process at `pid`, from a complete table read.
pub(crate) fn live_image_name(pid: ProcessId) -> Option<String> {
    process_snapshot()
        .ok()?
        .into_iter()
        .find(|row| row.pid == pid)
        .map(|row| row.name)
}

pub(crate) fn image_name_if_current(
    name: Option<&str>,
    created_ticks: Option<u64>,
    captured_at_ticks: u64,
) -> Option<String> {
    let name = name?;
    (created_ticks? <= captured_at_ticks).then(|| name.to_string())
}

#[cfg(target_os = "windows")]
fn read_pass() -> (PassEnd, Vec<ProcessRow>) {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return (
            PassEnd::SnapshotFailed(unsafe { GetLastError() }),
            Vec::new(),
        );
    }
    let mut rows = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut state = ReadState::Reading;
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) };
    while state == ReadState::Reading {
        if more == 0 {
            state = state.advance(ReadEvent::End(unsafe { GetLastError() }));
            break;
        }
        state = state.advance(ReadEvent::Row);
        rows.push(ProcessRow {
            pid: ProcessId::from(entry.th32ProcessID),
            parent: ProcessId::from(entry.th32ParentProcessID),
            name: process_identity::wide_buffer_to_string(&entry.szExeFile),
        });
        more = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };
    let end = match state {
        ReadState::Truncated(code) => PassEnd::Truncated(code),
        ReadState::Complete | ReadState::Reading => PassEnd::Complete,
    };
    (end, rows)
}

#[cfg(not(target_os = "windows"))]
fn read_pass() -> (PassEnd, Vec<ProcessRow>) {
    (PassEnd::Complete, Vec::new())
}

#[cfg(test)]
#[path = "process_table_tests.rs"]
mod tests;
