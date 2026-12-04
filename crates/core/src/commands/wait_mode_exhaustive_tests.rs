use super::*;
use crate::commands::wait::{WaitModeArgs, WaitPredicateArgs};

const REF: &str = "@s8f3k2p9:e1";

#[derive(Clone, Copy, Debug)]
struct Presence {
    ms: bool,
    element: bool,
    window: bool,
    text: bool,
    event: bool,
    window_id: bool,
    count: bool,
    app: bool,
}

fn presence(bits: u32) -> Presence {
    let on = |bit: u32| bits & (1 << bit) != 0;
    Presence {
        ms: on(0),
        element: on(1),
        window: on(2),
        text: on(3),
        event: on(4),
        window_id: on(5),
        count: on(6),
        app: on(7),
    }
}

const SURFACES: [Option<SurfaceWait>; 5] = [
    None,
    Some(SurfaceWait::Menu),
    Some(SurfaceWait::MenuClosed),
    Some(SurfaceWait::Notification),
    Some(SurfaceWait::Open(None)),
];

const PREDICATES: [(Option<&str>, bool, bool); 12] = [
    (None, false, false),
    (None, true, false),
    (None, false, true),
    (None, true, true),
    (Some("actionable"), false, false),
    (Some("actionable"), true, false),
    (Some("actionable"), false, true),
    (Some("actionable"), true, true),
    (Some("value"), false, false),
    (Some("value"), true, false),
    (Some("value"), false, true),
    (Some("value"), true, true),
];

fn build(
    p: Presence,
    surface: Option<SurfaceWait>,
    predicate: (Option<&str>, bool, bool),
) -> WaitArgs {
    WaitArgs {
        mode: WaitModeArgs {
            ms: p.ms.then_some(5),
            element: p.element.then(|| REF.to_string()),
            window: p.window.then(|| "Doc".to_string()),
            text: p.text.then(|| "hi".to_string()),
            surface,
            event: p.event.then(|| "window-opened".to_string()),
            window_id: p.window_id.then(|| "w1".to_string()),
        },
        predicate: WaitPredicateArgs {
            predicate: predicate.0.map(str::to_string),
            value: predicate.1.then(|| "v".to_string()),
            action: predicate.2.then(|| "click".to_string()),
            count: p.count.then_some(1),
        },
        timeout_ms: 1_000,
        app: p.app.then(|| "App".to_string()),
    }
}

fn expected(
    p: Presence,
    surface: Option<SurfaceWait>,
    predicate: (Option<&str>, bool, bool),
) -> Option<WaitKind> {
    let notification = surface == Some(SurfaceWait::Notification);
    let mut modes = Vec::new();
    if p.ms {
        modes.push(WaitKind::Sleep);
    }
    if p.element {
        modes.push(WaitKind::Element);
    }
    if p.window && !p.event {
        modes.push(WaitKind::Window);
    }
    if p.text && !notification {
        modes.push(WaitKind::Text);
    }
    match surface {
        Some(SurfaceWait::Menu | SurfaceWait::MenuClosed) => modes.push(WaitKind::Menu),
        Some(SurfaceWait::Notification) => modes.push(WaitKind::Notification),
        Some(SurfaceWait::Open(_)) => modes.push(WaitKind::Surface),
        None => {}
    }
    if p.event {
        modes.push(WaitKind::Event);
    }
    let [kind] = modes[..] else { return None };
    let has_predicate_options = predicate != (None, false, false);
    let (name, value, action) = predicate;
    let owned = match kind {
        WaitKind::Sleep => !p.window_id && !p.count && !p.app && !has_predicate_options,
        WaitKind::Element => {
            let predicate_ok = match name {
                None => !value && !action,
                Some("actionable") => !value,
                _ => value && !action,
            };
            predicate_ok && !p.window_id && !p.count && !p.app
        }
        WaitKind::Window | WaitKind::Notification => {
            !p.window_id && !p.count && !has_predicate_options
        }
        WaitKind::Text => !has_predicate_options,
        WaitKind::Menu | WaitKind::Surface | WaitKind::Event => !p.count && !has_predicate_options,
    };
    owned.then_some(kind)
}

#[test]
fn every_option_combination_parses_to_exactly_one_mode_or_invalid_args() {
    let mut checked = 0;
    for bits in 0..(1u32 << 8) {
        for surface in SURFACES {
            for predicate in PREDICATES {
                let p = presence(bits);
                let outcome = WaitMode::from_args(build(p, surface, predicate));
                match (expected(p, surface, predicate), outcome) {
                    (Some(kind), Ok(mode)) => assert_eq!(mode.kind(), kind, "{p:?} {surface:?}"),
                    (None, Err(err)) => assert_eq!(err.code(), "INVALID_ARGS"),
                    (want, got) => panic!(
                        "{p:?} {surface:?} {predicate:?}: expected {want:?}, got {:?}",
                        got.map(|mode| mode.kind())
                    ),
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 256 * 5 * 12);
}

#[test]
fn a_duration_wait_alone_needs_no_permission_and_nothing_else_is_duration_only() {
    let sleep = build(presence(1), None, (None, false, false));
    assert!(sleep.waits_on_duration_only());
    let text = build(presence(8), None, (None, false, false));
    assert!(!text.waits_on_duration_only());
    let sleep_with_action = build(presence(1), None, (None, false, true));
    assert!(!sleep_with_action.waits_on_duration_only());
}
