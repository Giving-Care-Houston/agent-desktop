use super::*;

fn record(number: i64, pid: i32, bounds: Rect, visible: bool) -> WindowRecord {
    WindowRecord {
        app_name: "app".into(),
        pid,
        title: None,
        window_number: number,
        bounds,
        visible,
        process_instance: None,
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}

const FRAME: fn() -> Rect = || rect(100.0, 100.0, 200.0, 100.0);

#[test]
fn to_screen_offsets_by_the_live_origin() {
    assert_eq!(
        to_screen(FRAME(), &point(5.0, 7.0)),
        Ok(point(105.0, 107.0))
    );
}

#[test]
fn to_screen_refuses_every_point_outside_the_half_open_frame() {
    for (x, y) in [
        (-0.5, 0.0),
        (0.0, -0.5),
        (200.0, 0.0),
        (0.0, 100.0),
        (f64::NAN, 0.0),
    ] {
        assert_eq!(
            to_screen(FRAME(), &point(x, y)),
            Err(Refusal::OutsideWindow),
            "({x}, {y})"
        );
    }
    assert!(to_screen(FRAME(), &point(199.9, 99.9)).is_ok());
}

#[test]
fn a_window_missing_from_the_on_screen_stack_is_not_on_screen() {
    let stack = [record(2, 20, FRAME(), true)];
    assert_eq!(
        admit(&stack, 1, &FRAME(), &point(150.0, 150.0)),
        Err(Refusal::NotOnScreen)
    );
}

#[test]
fn a_window_off_screen_is_refused() {
    let stack = [record(1, 10, FRAME(), false)];
    assert_eq!(
        admit(&stack, 1, &FRAME(), &point(150.0, 150.0)),
        Err(Refusal::NotOnScreen)
    );
}

#[test]
fn a_frame_that_moved_since_the_read_is_refused() {
    let stack = [record(1, 10, rect(110.0, 100.0, 200.0, 100.0), true)];
    assert_eq!(
        admit(&stack, 1, &FRAME(), &point(150.0, 150.0)),
        Err(Refusal::FrameChanged)
    );
}

#[test]
fn another_process_above_the_point_covers_the_target() {
    let stack = [
        record(2, 20, rect(140.0, 140.0, 50.0, 50.0), true),
        record(1, 10, FRAME(), true),
    ];
    assert_eq!(
        admit(&stack, 1, &FRAME(), &point(150.0, 150.0)),
        Err(Refusal::CoveredByOtherProcess {
            pid: 20,
            window_number: 2
        })
    );
}

#[test]
fn a_higher_sibling_of_the_same_app_refuses_the_click() {
    let stack = [
        record(2, 10, rect(140.0, 140.0, 50.0, 50.0), true),
        record(1, 10, FRAME(), true),
    ];
    assert_eq!(
        admit(&stack, 1, &FRAME(), &point(150.0, 150.0)),
        Err(Refusal::LowerSibling { window_number: 2 })
    );
}

#[test]
fn windows_above_that_miss_the_point_or_are_hidden_do_not_block() {
    let stack = [
        record(2, 20, rect(0.0, 0.0, 50.0, 50.0), true),
        record(3, 30, rect(140.0, 140.0, 50.0, 50.0), false),
        record(1, 10, FRAME(), true),
        record(4, 40, rect(140.0, 140.0, 50.0, 50.0), true),
    ];
    assert_eq!(admit(&stack, 1, &FRAME(), &point(150.0, 150.0)), Ok(()));
}

#[test]
fn every_refusal_is_not_delivered() {
    for refusal in [
        Refusal::UnknownWindow,
        Refusal::NotOnScreen,
        Refusal::FrameChanged,
        Refusal::OutsideWindow,
        Refusal::CoveredByOtherProcess {
            pid: 1,
            window_number: 2,
        },
        Refusal::LowerSibling { window_number: 2 },
    ] {
        let error = refusal.clone().into_error("w-1");
        assert_eq!(
            error.disposition,
            DeliverySemantics::not_delivered(),
            "{refusal:?}"
        );
    }
    assert_eq!(
        Refusal::UnknownWindow.into_error("w-1").code,
        ErrorCode::WindowNotFound
    );
}
