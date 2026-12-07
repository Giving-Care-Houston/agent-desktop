use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::time::Duration;

use agent_desktop_core::Deadline;
use rustix::event::PollFlags;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1::ExtDataControlSourceV1;

use crate::input::clipboard::data_control::{Session, marker_for, wait_for};
use crate::input::clipboard::formats::Target;
use crate::input::clipboard::payload::Payload;

const CONNECT_BUDGET_MS: u64 = 10_000;
const IDLE_SLICE_MS: u64 = 60_000;
const WRITE_BUDGET: Duration = Duration::from_secs(10);

/// One claimed Wayland selection: the connection and source that own it and
/// the targets the owner serves.
pub(crate) struct DataOwner {
    session: Session,
    targets: Vec<Target>,
    _source: ExtDataControlSourceV1,
}

pub(crate) fn is_wayland_key(display: &str) -> bool {
    display.starts_with('/')
}

/// Connects to the compositor socket `socket`, offers every target and sets
/// the selection, then waits for the compositor to settle it.
pub(crate) fn claim(socket: &str, payload: &Payload, nonce: &str) -> Result<DataOwner, String> {
    let deadline = Deadline::after(CONNECT_BUDGET_MS).map_err(|error| error.message)?;
    let mut session = Session::connect(Path::new(socket), deadline)
        .ok_or("the compositor does not offer ext-data-control")?;
    let source = session.create_source();
    for target in &payload.targets {
        source.offer(target.name.clone());
    }
    source.offer(marker_for(nonce));
    session.set_selection(Some(&source));
    session
        .settle(deadline)
        .ok_or("the compositor did not settle the selection")?;
    if session.state.cancelled {
        return Err("the compositor refused the selection".to_owned());
    }
    Ok(DataOwner {
        session,
        targets: payload.targets.clone(),
        _source: source,
    })
}

fn write_bounded(fd: OwnedFd, bytes: &[u8]) {
    let deadline = Deadline::from_duration(WRITE_BUDGET).ok();
    let Some(deadline) = deadline else { return };
    let mut file = File::from(fd);
    let mut written = 0;
    while written < bytes.len() {
        match file.write(&bytes[written..]) {
            Ok(0) => return,
            Ok(count) => written += count,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if !wait_for(file.as_fd(), PollFlags::OUT, deadline) {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

fn set_nonblocking(fd: &OwnedFd) {
    let flags = rustix::fs::fcntl_getfl(fd).unwrap_or(rustix::fs::OFlags::empty());
    let _ = rustix::fs::fcntl_setfl(fd, flags | rustix::fs::OFlags::NONBLOCK);
}

impl DataOwner {
    /// Serves requests until another client takes the selection or the
    /// connection ends. There is no timer: an owner that is never asked stays
    /// an owner.
    pub(crate) fn serve(&mut self) {
        loop {
            let Ok(slice) = Deadline::after(IDLE_SLICE_MS) else {
                return;
            };
            if self.session.pump(slice).is_none() || self.session.state.cancelled {
                return;
            }
            for (mime, fd) in std::mem::take(&mut self.session.state.sends) {
                let bytes = self
                    .targets
                    .iter()
                    .find(|target| target.name == mime)
                    .map(|target| target.bytes.clone());
                set_nonblocking(&fd);
                match bytes {
                    Some(bytes) => {
                        std::thread::spawn(move || write_bounded(fd, &bytes));
                    }
                    None => drop(fd),
                }
            }
        }
    }
}
