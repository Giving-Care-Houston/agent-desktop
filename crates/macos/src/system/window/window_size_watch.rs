use agent_desktop_core::Rect;

use super::window_postcondition::TOLERANCE;

const SETTLED_READS: u32 = 15;
const SETTLE_EPSILON: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SizeVerdict {
    Pending,
    Reached,
    Clamped(Rect),
}

/// Tells a window that reached the requested size from one the system held
/// at another size. A window cannot pass the edge of its display or its own
/// size limits, so a size that changed from `before`, differs from the request
/// and stops moving is the effect that landed, not a failed write.
pub(crate) struct SizeWatch {
    expected: Rect,
    before: Option<Rect>,
    anchor: Option<(f64, f64)>,
    unchanged_reads: u32,
}

impl SizeWatch {
    pub(crate) fn new(expected: Rect, before: Option<Rect>) -> Self {
        Self {
            expected,
            before,
            anchor: None,
            unchanged_reads: 0,
        }
    }

    pub(crate) fn observe(&mut self, actual: Rect) -> SizeVerdict {
        if close(actual, self.expected) {
            return SizeVerdict::Reached;
        }
        let size = (actual.width, actual.height);
        let held = self.anchor.is_some_and(|anchor| {
            (anchor.0 - size.0).abs() <= SETTLE_EPSILON
                && (anchor.1 - size.1).abs() <= SETTLE_EPSILON
        });
        if held {
            self.unchanged_reads += 1;
        } else {
            self.anchor = Some(size);
            self.unchanged_reads = 0;
        }
        let moved = self.before.is_some_and(|before| !close(actual, before));
        if moved && self.unchanged_reads >= SETTLED_READS {
            SizeVerdict::Clamped(actual)
        } else {
            SizeVerdict::Pending
        }
    }
}

fn close(a: Rect, b: Rect) -> bool {
    (a.width - b.width).abs() <= TOLERANCE && (a.height - b.height).abs() <= TOLERANCE
}

#[cfg(test)]
#[path = "window_size_watch_tests.rs"]
mod tests;
