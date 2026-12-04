use super::*;

fn frame() -> Extents {
    Extents {
        x: 100,
        y: 50,
        width: 200,
        height: 80,
    }
}

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

#[test]
fn a_point_inside_is_the_window_point_truncated() {
    assert_eq!(window_point(&frame(), &at(0.0, 0.0)), Ok((0, 0)));
    assert_eq!(window_point(&frame(), &at(199.9, 79.2)), Ok((199, 79)));
}

#[test]
fn a_point_on_or_past_the_far_edge_or_before_the_origin_is_outside() {
    for (x, y) in [
        (200.0, 10.0),
        (10.0, 80.0),
        (-1.0, 10.0),
        (10.0, -0.5),
        (f64::NAN, 1.0),
        (1.0, f64::INFINITY),
    ] {
        assert_eq!(window_point(&frame(), &at(x, y)), Err(Refusal::Outside));
    }
}

#[test]
fn an_empty_frame_has_no_geometry() {
    let empty = Extents {
        width: 0,
        ..frame()
    };
    assert_eq!(
        window_point(&empty, &at(0.0, 0.0)),
        Err(Refusal::NoGeometry)
    );
}

#[test]
fn only_the_windows_own_bus_name_is_the_same_application() {
    assert!(same_application(":1.42", ":1.42"));
    assert!(!same_application(":1.43", ":1.42"));
    assert!(!same_application("", ""));
}

#[test]
fn the_hit_is_tried_before_its_ancestors_and_the_nearest_wins() {
    let found: Result<_, ()> = find_pressable(5, 4, |n| Ok(*n <= 3), |n| Ok(Some(n - 1)));
    assert_eq!(found, Ok(Some(3)));
    let own: Result<_, ()> = find_pressable(5, 4, |_| Ok(true), |n| Ok(Some(n - 1)));
    assert_eq!(own, Ok(Some(5)));
}

#[test]
fn the_search_climbs_at_most_four_ancestors() {
    let reached: Result<_, ()> =
        find_pressable(10, ANCESTOR_DEPTH, |n| Ok(*n == 6), |n| Ok(Some(n - 1)));
    assert_eq!(reached, Ok(Some(6)));
    let missed: Result<_, ()> =
        find_pressable(10, ANCESTOR_DEPTH, |n| Ok(*n == 5), |n| Ok(Some(n - 1)));
    assert_eq!(missed, Ok(None));
}

#[test]
fn a_missing_parent_ends_the_search_and_a_read_error_ends_it_with_the_error() {
    let ended: Result<Option<u8>, ()> = find_pressable(1, 4, |_| Ok(false), |_| Ok(None));
    assert_eq!(ended, Ok(None));
    let failed: Result<Option<u8>, &str> = find_pressable(1, 4, |_| Err("read"), |_| Ok(None));
    assert_eq!(failed, Err("read"));
}
