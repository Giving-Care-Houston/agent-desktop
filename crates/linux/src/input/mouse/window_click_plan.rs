//! The pure decisions of the accessibility window click: where a
//! window-relative point lands on the screen, whether the element found there
//! belongs to the target window's application, and which element of the
//! ancestor chain is pressed.

use agent_desktop_core::Point;

use crate::tree::Extents;

pub(super) const ANCESTOR_DEPTH: usize = 4;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    NoGeometry,
    Outside,
}

/// The window-relative point as the integer point a window-coordinate query
/// takes, or why it has none. A point on the right or bottom edge is outside,
/// as the frame spans `[0, size)`.
pub(super) fn window_point(frame: &Extents, point: &Point) -> Result<(i32, i32), Refusal> {
    if frame.width <= 0 || frame.height <= 0 {
        return Err(Refusal::NoGeometry);
    }
    let inside =
        |value: f64, size: i32| value.is_finite() && value >= 0.0 && value < f64::from(size);
    if !inside(point.x, frame.width) || !inside(point.y, frame.height) {
        return Err(Refusal::Outside);
    }
    Ok((point.x as i32, point.y as i32))
}

/// Whether the element found at the point lives in the window's application.
/// A unique bus name is one application connection, so another application's
/// popup or window at the same point never matches.
pub(super) fn same_application(hit_bus: &str, window_bus: &str) -> bool {
    !hit_bus.is_empty() && hit_bus == window_bus
}

/// The first candidate, starting at `start` and climbing at most `depth`
/// ancestors, that `pressable` accepts.
pub(super) fn find_pressable<T, E>(
    start: T,
    depth: usize,
    mut pressable: impl FnMut(&T) -> Result<bool, E>,
    mut parent: impl FnMut(&T) -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    let mut current = start;
    for climbed in 0..=depth {
        if pressable(&current)? {
            return Ok(Some(current));
        }
        if climbed < depth {
            match parent(&current)? {
                Some(next) => current = next,
                None => return Ok(None),
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "window_click_plan_tests.rs"]
mod tests;
