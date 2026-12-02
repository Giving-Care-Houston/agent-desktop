use super::wayland::kept_session;
use super::x11::key_settle;

/// Ends this process's input before it exits. It first settles the last X11
/// key it sent, then stops the kept Wayland keyboard session.
pub fn end() {
    key_settle::settle_at_process_end();
    kept_session::end();
}
