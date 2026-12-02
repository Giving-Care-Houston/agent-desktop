//! How long this process stays on the accessibility bus after its last key.
//!
//! When the last announced AT-SPI client leaves the bus, at-spi2's ATK bridge
//! removes its key listener, and a focused GTK, Chromium or Electron
//! application that is still inside that listener crashes. A process that
//! never announced a listener is not that client, so only a process that
//! announced and sent a key settles. It settles once at its end, until the
//! last key is old enough to have been handled, and never between keys.
//! Safety properties: no key event waits, one end of process waits at most
//! `SETTLE`, and a process that announced no listener or sent no key waits for
//! nothing.

use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub(crate) const SETTLE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct KeyClock {
    pub(crate) announced: bool,
    pub(crate) last_key: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyEvent {
    Announced,
    KeySent(Instant),
    ProcessEnd(Instant),
}

static CLOCK: Mutex<KeyClock> = Mutex::new(KeyClock {
    announced: false,
    last_key: None,
});

/// The one transition function: the wait to pay for `event` in `state`, and
/// the state that follows. Only `ProcessEnd` can wait.
pub(crate) fn next(state: KeyClock, event: KeyEvent) -> (Duration, KeyClock) {
    match event {
        KeyEvent::Announced => (
            Duration::ZERO,
            KeyClock {
                announced: true,
                ..state
            },
        ),
        KeyEvent::KeySent(at) => (
            Duration::ZERO,
            KeyClock {
                last_key: Some(at),
                ..state
            },
        ),
        KeyEvent::ProcessEnd(now) => {
            let wait = match state {
                KeyClock {
                    announced: true,
                    last_key: Some(at),
                } => (at + SETTLE).saturating_duration_since(now).min(SETTLE),
                _ => Duration::ZERO,
            };
            (wait, KeyClock::default())
        }
    }
}

fn apply(event: KeyEvent) -> Duration {
    let mut clock = CLOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (wait, after) = next(*clock, event);
    *clock = after;
    wait
}

/// Records that this process announced itself as an accessibility listener.
pub(crate) fn mark_announced() {
    apply(KeyEvent::Announced);
}

/// Records that a key event was just sent through the X server.
pub(crate) fn mark_key_sent() {
    apply(KeyEvent::KeySent(Instant::now()));
}

/// Waits until the last key sent by this process is old enough to have been
/// handled. Work done after the key counts towards the wait.
pub(crate) fn settle_at_process_end() {
    let wait = apply(KeyEvent::ProcessEnd(Instant::now()));
    if !wait.is_zero() {
        thread::sleep(wait);
    }
}

#[cfg(test)]
#[path = "key_settle_tests.rs"]
mod tests;
