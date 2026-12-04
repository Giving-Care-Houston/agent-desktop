//! The refusal and pattern decisions of a window-relative click. They are
//! pure: each reads facts already gathered and answers before any pattern
//! call exists, so a refusal sends nothing.

use agent_desktop_core::{AdapterError, ErrorCode, Point, Rect};

pub(super) const ANCESTOR_DEPTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pattern {
    Invoke,
    Toggle,
    SelectionItem,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PatternSet {
    pub(super) invoke: bool,
    pub(super) toggle: bool,
    pub(super) selection_item: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Refusal {
    CoveredByOtherProcess { hit_pid: Option<u32> },
    CoveredByOtherWindow,
}

pub(super) fn to_screen(frame: &Rect, local: &Point) -> Option<Point> {
    let inside = (0.0..frame.width).contains(&local.x) && (0.0..frame.height).contains(&local.y);
    inside.then_some(Point {
        x: frame.x + local.x,
        y: frame.y + local.y,
    })
}

pub(super) fn admit_hit(
    hit_pid: Option<u32>,
    hit_root: Option<isize>,
    target_pid: u32,
    target_hwnd: isize,
) -> Result<(), Refusal> {
    if hit_pid != Some(target_pid) {
        return Err(Refusal::CoveredByOtherProcess { hit_pid });
    }
    if hit_root != Some(target_hwnd) {
        return Err(Refusal::CoveredByOtherWindow);
    }
    Ok(())
}

pub(super) fn choose_pattern(available: PatternSet) -> Option<Pattern> {
    if available.invoke {
        Some(Pattern::Invoke)
    } else if available.toggle {
        Some(Pattern::Toggle)
    } else if available.selection_item {
        Some(Pattern::SelectionItem)
    } else {
        None
    }
}

pub(super) fn find_actionable<T>(
    start: T,
    depth: usize,
    mut patterns_of: impl FnMut(&T) -> PatternSet,
    mut parent: impl FnMut(&T) -> Option<T>,
) -> Option<(T, Pattern)> {
    let mut current = start;
    for climbed in 0..=depth {
        if let Some(pattern) = choose_pattern(patterns_of(&current)) {
            return Some((current, pattern));
        }
        if climbed < depth {
            current = parent(&current)?;
        }
    }
    None
}

impl Refusal {
    pub(super) fn into_error(self, window_id: &str) -> AdapterError {
        let message = match self {
            Self::CoveredByOtherProcess { hit_pid } => format!(
                "Another application's window covers this point of window {window_id} (hit process {})",
                hit_pid.map_or_else(|| "unknown".to_owned(), |pid| pid.to_string())
            ),
            Self::CoveredByOtherWindow => format!(
                "Another window covers this point of window {window_id}; the element there belongs to a different top-level window"
            ),
        };
        AdapterError::new(ErrorCode::ActionFailed, message)
            .with_suggestion("Read the window again, or choose a point that is not covered")
            .unsent()
    }
}

#[cfg(test)]
#[path = "window_click_decide_tests.rs"]
mod tests;
