use super::RendererEffect::{CloseEndpoint, DestroyWindows, Exit, Serve, Spawn};
use super::RendererEvent::{
    Answered, Cleared, Closed, DisplayLost, Drew, Idle, LockLost, LockWon, Refused,
};
use super::RendererState::{Absent, Drawing, Exiting, Ready, Starting, Stopped};
use super::*;

const STATES: [RendererState; 6] = [Absent, Stopped, Starting, Ready, Drawing, Exiting];
const EVENTS: [RendererEvent; 9] = [
    Refused,
    Answered,
    LockWon,
    LockLost,
    Drew,
    Cleared,
    Idle,
    DisplayLost,
    Closed,
];

fn every_pair() -> impl Iterator<Item = (RendererState, RendererEvent)> {
    STATES
        .into_iter()
        .flat_map(|state| EVENTS.into_iter().map(move |event| (state, event)))
}

#[test]
fn the_table_covers_every_state_and_event_without_a_surprise_serve_or_exit() {
    assert_eq!(every_pair().count(), 54);
    for (state, event) in every_pair() {
        let (_, effects) = step(state, event);
        assert_eq!(
            effects.contains(&Serve),
            (state, event) == (Starting, LockWon),
            "{state:?} {event:?}"
        );
        assert_eq!(
            effects.contains(&Spawn),
            event == Refused && matches!(state, Absent | Stopped),
            "{state:?} {event:?}"
        );
    }
}

#[test]
fn a_renderer_that_loses_the_lock_exits_without_serving_or_drawing() {
    let (next, effects) = step(Starting, LockLost);
    assert_eq!((next, effects), (Stopped, vec![Exit]));
    for (state, event) in every_pair() {
        let (next, _) = step(state, event);
        assert!(
            !(state == Stopped && matches!(next, Ready | Drawing)),
            "a stopped renderer reached {next:?} on {event:?}"
        );
    }
    for event in EVENTS {
        let (next, _) = step(Stopped, event);
        assert_eq!(next == Starting, event == Refused);
    }
}

#[test]
fn leaving_drawing_other_than_to_drawing_destroys_the_windows() {
    for event in EVENTS {
        let (next, effects) = step(Drawing, event);
        if next != Drawing {
            assert!(
                effects.contains(&DestroyWindows),
                "Drawing {event:?} -> {next:?} left windows"
            );
        }
    }
}

#[test]
fn an_exiting_renderer_closes_its_endpoint_before_it_stops() {
    for state in [Ready, Drawing] {
        for event in [Idle, DisplayLost] {
            let (next, effects) = step(state, event);
            if next == Exiting {
                assert!(effects.contains(&CloseEndpoint));
            }
        }
    }
    assert_eq!(step(Drawing, Idle).0, Drawing);
    assert_eq!(step(Exiting, Closed), (Stopped, vec![Exit]));
}

fn spawns_over(refusals: usize, start: RendererState) -> usize {
    let mut state = start;
    let mut spawned = 0;
    for _ in 0..refusals {
        let (next, effects) = step(state, Refused);
        spawned += effects.iter().filter(|effect| **effect == Spawn).count();
        state = next;
    }
    spawned
}

#[test]
fn a_client_meeting_refusals_spawns_exactly_once() {
    for start in [Absent, Stopped] {
        for refusals in 1..8 {
            assert_eq!(spawns_over(refusals, start), 1, "{start:?} x{refusals}");
        }
    }
}

#[test]
fn an_answer_ends_the_wait_and_never_spawns() {
    let (state, effects) = step(Absent, Refused);
    assert_eq!((state, effects), (Starting, vec![Spawn]));
    assert_eq!(step(state, Answered), (Ready, vec![]));
    assert_eq!(step(Absent, Answered), (Ready, vec![]));
    assert!(step(Ready, Refused).1.is_empty());
}

#[test]
fn drawing_and_clearing_move_between_ready_and_drawing() {
    assert_eq!(step(Ready, Drew).0, Drawing);
    assert_eq!(step(Drawing, Drew).0, Drawing);
    assert_eq!(step(Drawing, Cleared), (Ready, vec![DestroyWindows]));
    assert_eq!(step(Ready, Cleared).0, Ready);
}
