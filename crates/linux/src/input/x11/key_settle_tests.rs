use std::time::{Duration, Instant};

use super::{KeyClock, KeyEvent, SETTLE, next};

const STEP_MS: [u64; 5] = [0, 1, 150, 200, 450];

fn ms(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

fn clocks(base: Instant) -> Vec<KeyClock> {
    let mut all = Vec::new();
    for announced in [false, true] {
        all.push(KeyClock {
            announced,
            last_key: None,
        });
        for step in STEP_MS {
            all.push(KeyClock {
                announced,
                last_key: Some(ms(base, step)),
            });
        }
    }
    all
}

fn events(base: Instant) -> Vec<KeyEvent> {
    let mut all = vec![KeyEvent::Announced];
    for step in STEP_MS {
        all.push(KeyEvent::KeySent(ms(base, step)));
        all.push(KeyEvent::ProcessEnd(ms(base, step)));
    }
    all
}

#[test]
fn only_a_process_end_ever_waits() {
    let base = Instant::now();
    for state in clocks(base) {
        for event in events(base) {
            if !matches!(event, KeyEvent::ProcessEnd(_)) {
                assert_eq!(next(state, event).0, Duration::ZERO, "{state:?} {event:?}");
            }
        }
    }
}

#[test]
fn a_process_end_waits_at_most_the_settle() {
    let base = Instant::now();
    for state in clocks(base) {
        for event in events(base) {
            assert!(next(state, event).0 <= SETTLE, "{state:?} {event:?}");
        }
    }
}

#[test]
fn a_process_end_waits_only_when_a_listener_was_announced_and_a_key_was_sent() {
    let base = Instant::now();
    for state in clocks(base) {
        let end = KeyEvent::ProcessEnd(base);
        let waits = !next(state, end).0.is_zero();
        assert_eq!(
            waits,
            state.announced && state.last_key.is_some(),
            "{state:?}"
        );
    }
}

#[test]
fn a_process_end_settles_once_and_the_next_end_waits_for_nothing() {
    let base = Instant::now();
    for state in clocks(base) {
        let end = KeyEvent::ProcessEnd(base);
        let (_, after) = next(state, end);
        assert_eq!(next(after, end), (Duration::ZERO, KeyClock::default()));
    }
}

#[test]
fn the_wait_is_what_remains_of_the_settle_since_the_last_key() {
    let sent = Instant::now();
    let state = KeyClock {
        announced: true,
        last_key: Some(sent),
    };
    let wait = |step| next(state, KeyEvent::ProcessEnd(ms(sent, step))).0;
    assert_eq!(wait(0), SETTLE);
    assert_eq!(wait(150), SETTLE - Duration::from_millis(150));
    assert_eq!(wait(200), Duration::ZERO);
    assert_eq!(wait(450), Duration::ZERO);
}

#[test]
fn a_batch_of_keys_pays_one_settle_for_the_last_key_only() {
    let base = Instant::now();
    let (_, mut state) = next(KeyClock::default(), KeyEvent::Announced);
    let mut paid = Duration::ZERO;
    for key in 0..20u64 {
        let (wait, after) = next(state, KeyEvent::KeySent(ms(base, key)));
        paid += wait;
        state = after;
    }
    let (wait, _) = next(state, KeyEvent::ProcessEnd(ms(base, 20)));
    assert_eq!(paid, Duration::ZERO);
    assert_eq!(wait, SETTLE - Duration::from_millis(1));
}
