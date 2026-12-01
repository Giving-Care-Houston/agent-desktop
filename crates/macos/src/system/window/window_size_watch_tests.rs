use super::*;

fn size(width: f64, height: f64) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

fn feed(watch: &mut SizeWatch, actual: Rect, reads: u32) -> SizeVerdict {
    let mut verdict = SizeVerdict::Pending;
    for _ in 0..reads {
        verdict = watch.observe(actual);
    }
    verdict
}

#[test]
fn a_window_at_the_requested_size_is_reached() {
    let mut watch = SizeWatch::new(size(900.0, 600.0), Some(size(600.0, 400.0)));
    assert_eq!(watch.observe(size(901.0, 599.0)), SizeVerdict::Reached);
}

#[test]
fn a_window_held_at_a_smaller_size_than_requested_is_reported_at_that_size() {
    let mut watch = SizeWatch::new(size(1150.0, 600.0), Some(size(600.0, 400.0)));
    let held = size(1000.0, 600.0);
    assert_eq!(feed(&mut watch, held, SETTLED_READS), SizeVerdict::Pending);
    assert_eq!(watch.observe(held), SizeVerdict::Clamped(held));
}

#[test]
fn a_size_that_is_still_changing_stays_pending() {
    let mut watch = SizeWatch::new(size(1150.0, 600.0), Some(size(600.0, 400.0)));
    for step in 0..40 {
        let verdict = watch.observe(size(700.0 + f64::from(step) * 5.0, 600.0));
        assert_eq!(verdict, SizeVerdict::Pending);
    }
}

#[test]
fn a_size_drifting_slowly_within_tolerance_per_sample_stays_pending() {
    for delta in [2.0_f64, 1.0, 0.2] {
        let mut watch = SizeWatch::new(size(1150.0, 600.0), Some(size(600.0, 400.0)));
        for step in 0..40 {
            let verdict = watch.observe(size(700.0 + f64::from(step) * delta, 600.0));
            assert_eq!(verdict, SizeVerdict::Pending);
        }
    }
}

#[test]
fn a_window_that_never_changed_size_is_not_called_landed() {
    let before = size(600.0, 400.0);
    let mut watch = SizeWatch::new(size(1150.0, 600.0), Some(before));
    assert_eq!(feed(&mut watch, before, 100), SizeVerdict::Pending);
}

#[test]
fn an_unreadable_starting_size_never_claims_a_clamp() {
    let mut watch = SizeWatch::new(size(1150.0, 600.0), None);
    assert_eq!(
        feed(&mut watch, size(1000.0, 600.0), 100),
        SizeVerdict::Pending
    );
}
