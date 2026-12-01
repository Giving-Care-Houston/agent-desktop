use crate::{
    AdapterError, Deadline, DeliverySemantics, DisplayInfo, ErrorCode, Point, Rect,
    adapter::PlatformAdapter,
};

pub(crate) fn point_on_any_display(point: &Point, displays: &[DisplayInfo]) -> bool {
    displays
        .iter()
        .any(|display| rect_contains(&display.bounds, point))
}

fn rect_contains(rect: &Rect, point: &Point) -> bool {
    point.x >= rect.x
        && point.x < rect.x + rect.width
        && point.y >= rect.y
        && point.y < rect.y + rect.height
}

/// Refuses a pointer aim outside every display before any input is sent. A
/// platform that cannot list its displays leaves the aim unchecked, because
/// only a proven absence from every display refuses.
pub(crate) fn require_point_on_display(
    adapter: &dyn PlatformAdapter,
    point: &Point,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let Ok(displays) = adapter.list_displays(deadline) else {
        return Ok(());
    };
    if displays.is_empty() || point_on_any_display(point, &displays) {
        return Ok(());
    }
    Err(AdapterError::new(
        ErrorCode::ActionFailed,
        format!(
            "The pointer aim ({}, {}) is outside every display, so no pointer can be there",
            point.x, point.y
        ),
    )
    .with_suggestion(
        "Aim inside a display listed by `list-displays`, or scroll the element into view first.",
    )
    .with_disposition(DeliverySemantics::not_delivered()))
}

#[cfg(test)]
#[path = "point_display_tests.rs"]
mod tests;
