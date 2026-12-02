//! The text of a control that exposes `TextPattern` and no `ValuePattern`.
//!
//! A rich-text body, a document pane, or a code editor carries its content in
//! the pattern's document range. The live read of one element takes it as the
//! element's value, so `get` returns what a person reads. A walk never does:
//! a page-sized document in every node would cost a cross-process read for
//! each text control it visits.

use agent_desktop_core::{AdapterError, Deadline};

use super::element::UIAElement;
use super::properties::ElementProperties;
use super::properties::property_ids::TreeProperty;
use super::properties::property_outcome::{MAX_EVIDENCE_CHARS, PropertyOutcome, PropertyValue};

const DOCUMENT_READ_CHARS: usize = 65_536;

pub(crate) fn wants_document_text(properties: &ElementProperties) -> bool {
    properties.is_true(TreeProperty::TextAvailable)
        && !properties.is_true(TreeProperty::ValueAvailable)
        && !properties.is_secure()
}

pub(crate) fn document_outcome(text: String) -> PropertyOutcome {
    let length = text.chars().count();
    if length > MAX_EVIDENCE_CHARS {
        PropertyOutcome::Oversize(length)
    } else {
        PropertyOutcome::Known(PropertyValue::Text(text))
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn read_live_with_document_text(
    element: &UIAElement,
    deadline: Deadline,
) -> (ElementProperties, Vec<AdapterError>) {
    use super::properties::read_live_bounded;
    use uiautomation::patterns::UITextPattern;

    let (mut properties, errors) = read_live_bounded(element, deadline);
    if wants_document_text(&properties) && !deadline.is_expired() {
        let text = element
            .0
            .get_pattern::<UITextPattern>()
            .and_then(|pattern| pattern.get_document_range())
            .and_then(|range| range.get_text(DOCUMENT_READ_CHARS as i32));
        if let Ok(text) = text {
            properties.set(TreeProperty::Value, document_outcome(text));
        }
    }
    (properties, errors)
}

#[cfg(test)]
#[path = "document_text_tests.rs"]
mod tests;
