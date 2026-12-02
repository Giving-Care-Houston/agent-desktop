use super::*;

fn size(width: f64, height: f64) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

fn feed(watch: &mut GeometryWatch, actual: Rect, reads: u32) -> GeometryVerdict {
    let mut verdict = GeometryVerdict::Pending;
    for _ in 0..reads {
        verdict = watch.observe(actual);
    }
    verdict
}

#[test]
fn a_window_at_the_requested_size_is_reached() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Size,
        size(900.0, 600.0),
        Some(size(600.0, 400.0)),
    );
    assert_eq!(watch.observe(size(901.0, 599.0)), GeometryVerdict::Reached);
}

#[test]
fn a_window_held_at_a_smaller_size_than_requested_is_reported_at_that_size() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Size,
        size(1150.0, 600.0),
        Some(size(600.0, 400.0)),
    );
    let held = size(1000.0, 600.0);
    assert_eq!(
        feed(&mut watch, held, SETTLED_READS),
        GeometryVerdict::Pending
    );
    assert_eq!(watch.observe(held), GeometryVerdict::Clamped(held));
}

#[test]
fn a_size_that_is_still_changing_stays_pending() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Size,
        size(1150.0, 600.0),
        Some(size(600.0, 400.0)),
    );
    for step in 0..40 {
        let verdict = watch.observe(size(700.0 + f64::from(step) * 5.0, 600.0));
        assert_eq!(verdict, GeometryVerdict::Pending);
    }
}

#[test]
fn a_size_drifting_slowly_within_tolerance_per_sample_stays_pending() {
    for delta in [2.0_f64, 1.0, 0.2] {
        let mut watch = GeometryWatch::new(
            GeometryAxis::Size,
            size(1150.0, 600.0),
            Some(size(600.0, 400.0)),
        );
        for step in 0..40 {
            let verdict = watch.observe(size(700.0 + f64::from(step) * delta, 600.0));
            assert_eq!(verdict, GeometryVerdict::Pending);
        }
    }
}

#[test]
fn a_window_that_never_changed_size_is_not_called_landed() {
    let before = size(600.0, 400.0);
    let mut watch = GeometryWatch::new(GeometryAxis::Size, size(1150.0, 600.0), Some(before));
    assert_eq!(feed(&mut watch, before, 100), GeometryVerdict::Pending);
}

#[test]
fn an_unreadable_starting_size_never_claims_a_clamp() {
    let mut watch = GeometryWatch::new(GeometryAxis::Size, size(1150.0, 600.0), None);
    assert_eq!(
        feed(&mut watch, size(1000.0, 600.0), 100),
        GeometryVerdict::Pending
    );
}

fn at(x: f64, y: f64) -> Rect {
    Rect {
        x,
        y,
        width: 800.0,
        height: 600.0,
    }
}

#[test]
fn a_window_at_the_requested_position_is_reached_whatever_its_size() {
    let mut watch = GeometryWatch::new(GeometryAxis::Position, at(100.0, 80.0), Some(at(0.0, 0.0)));
    let mut resized = at(101.0, 79.0);
    resized.width = 1.0;
    assert_eq!(watch.observe(resized), GeometryVerdict::Reached);
}

#[test]
fn a_window_held_short_of_the_requested_position_is_reported_where_it_stopped() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Position,
        at(2500.0, 100.0),
        Some(at(0.0, 100.0)),
    );
    let held = at(1880.0, 100.0);
    assert_eq!(
        feed(&mut watch, held, SETTLED_READS),
        GeometryVerdict::Pending
    );
    assert_eq!(watch.observe(held), GeometryVerdict::Clamped(held));
}

#[test]
fn a_position_that_is_still_moving_stays_pending() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Position,
        at(2500.0, 100.0),
        Some(at(0.0, 100.0)),
    );
    for step in 0..40 {
        let verdict = watch.observe(at(10.0 + f64::from(step) * 5.0, 100.0));
        assert_eq!(verdict, GeometryVerdict::Pending);
    }
}

#[test]
fn a_position_that_never_left_its_start_is_not_a_clamp() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Position,
        at(2500.0, 100.0),
        Some(at(0.0, 100.0)),
    );
    assert_eq!(
        feed(&mut watch, at(0.0, 100.0), SETTLED_READS * 2),
        GeometryVerdict::Pending
    );
}

#[test]
fn a_size_change_alone_does_not_move_a_position_watch() {
    let mut watch = GeometryWatch::new(
        GeometryAxis::Position,
        at(2500.0, 100.0),
        Some(at(0.0, 100.0)),
    );
    let mut verdict = GeometryVerdict::Pending;
    for step in 0..40 {
        let mut frame = at(0.0, 100.0);
        frame.width = 800.0 + f64::from(step) * 7.0;
        verdict = watch.observe(frame);
    }
    assert_eq!(verdict, GeometryVerdict::Pending);
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn state_key(watch: &GeometryWatch) -> (Option<(i64, i64)>, u32) {
    let anchor = watch
        .anchor
        .map(|(a, b)| ((a * 4.0) as i64, (b * 4.0) as i64));
    (anchor, watch.unchanged_reads)
}

#[test]
fn every_read_sequence_to_depth_forty_keeps_the_verdict_properties() {
    const DEPTH: usize = 40;
    let target = frame(2500.0, 100.0, 1150.0, 600.0);
    let before = frame(0.0, 100.0, 600.0, 400.0);
    let reads = [
        target,
        frame(2501.0, 99.0, 1151.0, 601.0),
        before,
        frame(1880.0, 100.0, 1000.0, 600.0),
        frame(1200.0, 100.0, 800.0, 500.0),
    ];
    for axis in [GeometryAxis::Position, GeometryAxis::Size] {
        let start = GeometryWatch::new(axis, target, Some(before));
        let mut seen = std::collections::HashSet::new();
        let mut frontier = vec![start];
        for _ in 0..DEPTH {
            let mut next = Vec::new();
            for watch in frontier {
                for read in reads {
                    let mut after = watch.clone();
                    let verdict = after.observe(read);
                    assert_eq!(
                        matches!(verdict, GeometryVerdict::Reached),
                        axis.close(read, target),
                        "Reached must mean the requested {axis:?}"
                    );
                    if let GeometryVerdict::Clamped(held) = verdict {
                        assert_eq!(held, read);
                        assert!(!axis.close(read, target));
                        assert!(!axis.close(read, before));
                        assert!(after.unchanged_reads >= SETTLED_READS);
                    }
                    if seen.insert(state_key(&after)) {
                        next.push(after);
                    }
                }
            }
            frontier = next;
        }
        assert!(
            seen.len() > 40,
            "explored {} states for {axis:?}",
            seen.len()
        );
    }
}
