//! The refusal decisions of a window-relative click. They are pure: each reads
//! a front-to-back window stack and the live frame, and answers before any
//! accessibility call or event exists, so a refusal sends nothing.

use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode, Point, Rect};

use crate::system::window::cg_window::WindowRecord;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Refusal {
    UnknownWindow,
    NotOnScreen,
    FrameChanged,
    OutsideWindow,
    CoveredByOtherProcess { pid: i32, window_number: i64 },
    LowerSibling { window_number: i64 },
}

pub(super) fn to_screen(bounds: Rect, local: &Point) -> Result<Point, Refusal> {
    let inside = (0.0..bounds.width).contains(&local.x) && (0.0..bounds.height).contains(&local.y);
    if !inside {
        return Err(Refusal::OutsideWindow);
    }
    Ok(Point {
        x: bounds.x + local.x,
        y: bounds.y + local.y,
    })
}

fn contains(bounds: &Rect, point: &Point) -> bool {
    point.x >= bounds.x
        && point.x < bounds.x + bounds.width
        && point.y >= bounds.y
        && point.y < bounds.y + bounds.height
}

/// Admits the click when no visible window above the target holds the screen
/// point. A window of another process above it would take the click; a window
/// of the same application above it means the click could reorder the app's
/// windows.
pub(super) fn admit(
    stack: &[WindowRecord],
    target: i64,
    frame: &Rect,
    screen: &Point,
) -> Result<(), Refusal> {
    let record = stack
        .iter()
        .find(|record| record.window_number == target)
        .ok_or(Refusal::UnknownWindow)?;
    if !record.visible {
        return Err(Refusal::NotOnScreen);
    }
    if &record.bounds != frame {
        return Err(Refusal::FrameChanged);
    }
    for above in stack
        .iter()
        .take_while(|above| above.window_number != target)
    {
        if !above.visible || !contains(&above.bounds, screen) {
            continue;
        }
        return Err(if above.pid == record.pid {
            Refusal::LowerSibling {
                window_number: above.window_number,
            }
        } else {
            Refusal::CoveredByOtherProcess {
                pid: above.pid,
                window_number: above.window_number,
            }
        });
    }
    Ok(())
}

impl Refusal {
    pub(super) fn into_error(self, window_id: &str) -> AdapterError {
        let error = match self {
            Self::UnknownWindow => {
                crate::system::window::window_resolve::window_not_found(window_id)
            }
            Self::NotOnScreen => AdapterError::new(
                ErrorCode::ActionNotSupported,
                "Window-relative clicks require an on-screen window",
            ),
            Self::FrameChanged => {
                AdapterError::new(ErrorCode::StaleRef, "Window frame changed before the click")
                    .with_suggestion("Run 'list-windows' again before retrying")
            }
            Self::OutsideWindow => AdapterError::new(
                ErrorCode::InvalidArgs,
                "--window-xy must be inside the window frame",
            ),
            Self::CoveredByOtherProcess { pid, window_number } => AdapterError::new(
                ErrorCode::ActionFailed,
                "Another application's window covers that point of the window",
            )
            .with_details(serde_json::json!({
                "covering_pid": pid,
                "covering_window": format!("w-{window_number}"),
            })),
            Self::LowerSibling { window_number } => AdapterError::new(
                ErrorCode::ActionNotSupported,
                "Clicking a window behind another window of its app can change window order",
            )
            .with_details(serde_json::json!({
                "covering_window": format!("w-{window_number}"),
            }))
            .with_suggestion("Use a ref action or choose the frontmost window of that app"),
        };
        error.with_disposition(DeliverySemantics::not_delivered())
    }
}

#[cfg(test)]
#[path = "window_hit_tests.rs"]
mod tests;
