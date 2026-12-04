//! The CLI side of the renderer: it sends one control to the renderer of the
//! display, starting the renderer first when none runs, and respawns it once
//! when the one it met was exiting.
use std::io;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use agent_desktop_core::{AdapterError, CursorOverlayControl, Deadline, ErrorCode};
use serde_json::Value;

use super::endpoint::{Endpoint, draw_request, read_line, write_line};
use super::lifecycle::{RendererEffect, RendererEvent, RendererState, step};
use super::process;

const FIRST_PAUSE: Duration = Duration::from_millis(5);
const LONGEST_PAUSE: Duration = Duration::from_millis(50);

enum Attempt {
    Answered(Value),
    Refused,
}

fn connection_error(fault: impl std::fmt::Display) -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "The X11 cursor renderer did not answer",
    )
    .with_platform_detail(fault.to_string())
}

/// Whether `control` may start a renderer: only one that draws. A control
/// that removes, hides, shows or follows has nothing to do without one.
pub(crate) fn may_start(control: &CursorOverlayControl) -> bool {
    !(control.is_disable() || control.is_transient() || control.is_caret_follow())
}

fn hung_up(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
    )
}

fn attempt(
    endpoint: &Endpoint,
    control: &CursorOverlayControl,
    deadline: Deadline,
) -> Result<Attempt, AdapterError> {
    let stream = match UnixStream::connect(&endpoint.socket) {
        Ok(stream) => stream,
        Err(fault) if hung_up(fault.kind()) => return Ok(Attempt::Refused),
        Err(fault) => return Err(connection_error(fault)),
    };
    let remaining = deadline.remaining().max(Duration::from_millis(1));
    stream
        .set_write_timeout(Some(remaining))
        .map_err(connection_error)?;
    let request = draw_request(control).map_err(connection_error)?;
    match write_line(&stream, &request).and_then(|()| read_line(&stream, remaining)) {
        Ok(reply) => Ok(Attempt::Answered(reply)),
        Err(fault) if hung_up(fault.kind()) => Ok(Attempt::Refused),
        Err(fault)
            if matches!(
                fault.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Err(AdapterError::timeout(
                "The X11 cursor renderer did not answer in time",
            ))
        }
        Err(fault) => Err(connection_error(fault)),
    }
}

/// Plays `control` on the renderer for `display`. Capture holds the same
/// lock, so a screenshot never sees a cursor drawn while it conceals them.
pub(crate) fn update(
    display: &str,
    control: &CursorOverlayControl,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    if control
        .style()
        .is_some_and(|style| !style.images().is_empty())
    {
        return Err(AdapterError::not_supported("custom cursor images on X11"));
    }
    let endpoint = Endpoint::for_current(display)?;
    let _exclusive =
        crate::system::overlay::cursor_overlay::exclusive(deadline, "cursor overlay update")?;
    let mut state = RendererState::Absent;
    let mut pause = FIRST_PAUSE;
    loop {
        match attempt(&endpoint, control, deadline)? {
            Attempt::Answered(reply) => {
                return match reply["ok"].as_bool() {
                    Some(true) => Ok(()),
                    _ => Err(AdapterError::new(
                        ErrorCode::ActionFailed,
                        reply["message"]
                            .as_str()
                            .unwrap_or("The X11 cursor renderer refused the control"),
                    )),
                };
            }
            Attempt::Refused if !may_start(control) => {
                return if control.is_disable() {
                    crate::system::overlay::cursor_overlay::remove_retained(
                        display,
                        control.session_id(),
                    )
                } else {
                    Ok(())
                };
            }
            Attempt::Refused => {
                let (next, effects) = step(state, RendererEvent::Refused);
                state = next;
                if effects.contains(&RendererEffect::Spawn) && !process::start(display)? {
                    return Err(AdapterError::not_supported(
                        "the X11 cursor overlay needs the agent-desktop binary to start its renderer",
                    ));
                }
                if deadline.is_expired() {
                    return Err(AdapterError::timeout(
                        "The X11 cursor renderer did not start in time",
                    ));
                }
                std::thread::sleep(pause.min(deadline.remaining()));
                pause = (pause * 2).min(LONGEST_PAUSE);
            }
        }
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
