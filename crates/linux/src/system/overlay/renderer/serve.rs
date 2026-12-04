//! The renderer's loop. It accepts one control per connection, plays it on
//! the stage and answers once the server has the result on screen. Between
//! controls it sleeps until the next session check, the idle limit or the
//! display going away.
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use agent_desktop_core::AdapterError;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value, json};

use super::endpoint::{Endpoint, parse_request, peer_is_trusted, read_line, write_line};
use super::lifecycle::{RendererEffect, RendererEvent, RendererState, step};
use super::stage::Stage;
use super::watch::{SessionWatch, classify, read_manifest};
use crate::system::overlay::cursor_overlay::error;

const WATCH_EVERY: Duration = Duration::from_millis(1500);
/// How long the renderer stays with no cursor to draw before it exits.
pub(crate) const IDLE_EXIT: Duration = Duration::from_secs(30);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const REFUSED_PEER: &str =
    "the renderer only serves the agent-desktop binary of the user that runs it";

/// The renderer's answer to one control: `{"ok": true}`, or `ok: false`
/// with a `message`.
pub(crate) fn reply(outcome: Result<(), String>) -> Value {
    match outcome {
        Ok(()) => json!({"ok": true}),
        Err(message) => json!({"ok": false, "message": message}),
    }
}

pub(crate) struct Server {
    stage: Stage,
    listener: UnixListener,
    endpoint: Endpoint,
    state: RendererState,
    watch: SessionWatch,
    watched_at: Instant,
    idle_since: Instant,
}

impl Server {
    pub(crate) fn new(stage: Stage, listener: UnixListener, endpoint: Endpoint) -> Self {
        let now = Instant::now();
        Self {
            stage,
            listener,
            endpoint,
            state: RendererState::Ready,
            watch: SessionWatch::default(),
            watched_at: now,
            idle_since: now,
        }
    }

    /// Serves until idle or until the display goes away. The windows are
    /// gone and the socket removed before this returns, so the caller
    /// releases the lock on a renderer that no longer accepts.
    pub(crate) fn run(mut self) -> Result<(), AdapterError> {
        let served = self.serve();
        if !self
            .apply(RendererEvent::Closed)
            .contains(&RendererEffect::Exit)
        {
            return Err(error("The renderer closed without reaching its exit"));
        }
        served
    }

    fn apply(&mut self, event: RendererEvent) -> Vec<RendererEffect> {
        let (next, effects) = step(self.state, event);
        self.state = next;
        if effects.contains(&RendererEffect::DestroyWindows) {
            let _ = self.stage.remove(None);
        }
        if effects.contains(&RendererEffect::CloseEndpoint) {
            let _ = std::fs::remove_file(&self.endpoint.socket);
        }
        effects
    }

    fn serve(&mut self) -> Result<(), AdapterError> {
        loop {
            let now = Instant::now();
            self.watch_sessions(now);
            if self.stage.is_empty() {
                if now.saturating_duration_since(self.idle_since) >= IDLE_EXIT
                    && self
                        .apply(RendererEvent::Idle)
                        .contains(&RendererEffect::CloseEndpoint)
                {
                    return Ok(());
                }
            } else {
                self.idle_since = now;
            }
            if self.stage.display_lost() {
                self.apply(RendererEvent::DisplayLost);
                return Err(error("The display closed the renderer's link"));
            }
            let readable = match self.wait(now) {
                Ok(readable) => readable,
                Err(fault) => {
                    self.apply(RendererEvent::DisplayLost);
                    return Err(error(fault));
                }
            };
            if readable {
                while let Ok((stream, _)) = self.listener.accept() {
                    let _ = self.accept(&stream);
                }
            }
        }
    }

    fn wait(&self, now: Instant) -> io::Result<bool> {
        let next = self.watched_at + WATCH_EVERY;
        let timeout = next.saturating_duration_since(now).min(IDLE_EXIT);
        let mut fds = [
            PollFd::new(&self.listener, PollFlags::IN),
            PollFd::from_borrowed_fd(self.stage.link(), PollFlags::IN),
        ];
        let timeout = Timespec::try_from(timeout).map_err(io::Error::other)?;
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) => Ok(fds[0].revents().contains(PollFlags::IN)),
            Err(rustix::io::Errno::INTR) => Ok(false),
            Err(errno) => Err(errno.into()),
        }
    }

    fn watch_sessions(&mut self, now: Instant) {
        if now.saturating_duration_since(self.watched_at) < WATCH_EVERY {
            return;
        }
        self.watched_at = now;
        for session in self.stage.sessions() {
            if self
                .watch
                .observe(&session, classify(read_manifest(&session)))
            {
                let _ = self.stage.remove(Some(&session));
            }
        }
        self.watch.keep_only(&self.stage.sessions());
        self.settle();
    }

    fn settle(&mut self) {
        let event = if self.stage.is_empty() {
            RendererEvent::Cleared
        } else {
            RendererEvent::Drew
        };
        self.apply(event);
    }

    fn accept(&mut self, stream: &UnixStream) -> io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;
        if !peer_is_trusted(stream) {
            return write_line(stream, &reply(Err(REFUSED_PEER.to_owned())));
        }
        let outcome = read_line(stream, CONNECTION_TIMEOUT)
            .map_err(|fault| fault.to_string())
            .and_then(parse_request)
            .and_then(|control| {
                control
                    .validate()
                    .and_then(|()| self.stage.apply(&control))
                    .map_err(|fault| fault.message)
            });
        self.settle();
        write_line(stream, &reply(outcome))
    }
}
