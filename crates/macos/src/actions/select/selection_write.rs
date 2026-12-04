//! A selection write is judged by what the element shows afterwards, never by
//! the code it returned alone: a code can report failure after the app acted.

use std::time::Duration;

use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};

pub(crate) const FULL_SETTLE: Duration = Duration::from_millis(300);
pub(crate) const REFUSED_SETTLE: Duration = Duration::from_millis(40);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteCode {
    Accepted,
    Refused,
    Uncertain,
    NotSent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resolution {
    Verified,
    NotDelivered,
    Unverified,
    Uncertain,
    NotSent,
}

impl WriteCode {
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn from_ax(error: i32) -> Self {
        use accessibility_sys::{
            kAXErrorAPIDisabled, kAXErrorActionUnsupported, kAXErrorAttributeUnsupported,
            kAXErrorIllegalArgument, kAXErrorInvalidUIElement, kAXErrorNoValue,
            kAXErrorNotImplemented, kAXErrorSuccess,
        };
        match error {
            e if e == kAXErrorSuccess => Self::Accepted,
            e if e == kAXErrorActionUnsupported
                || e == kAXErrorAttributeUnsupported
                || e == kAXErrorNotImplemented
                || e == kAXErrorNoValue
                || e == kAXErrorIllegalArgument =>
            {
                Self::Refused
            }
            e if e == kAXErrorAPIDisabled || e == kAXErrorInvalidUIElement => Self::NotSent,
            _ => Self::Uncertain,
        }
    }

    pub(crate) fn readback_budget(self) -> Option<Duration> {
        match self {
            Self::Accepted | Self::Uncertain => Some(FULL_SETTLE),
            Self::Refused => Some(REFUSED_SETTLE),
            Self::NotSent => None,
        }
    }

    pub(crate) fn resolve(self, shown: bool) -> Resolution {
        match (self, shown) {
            (Self::NotSent, _) => Resolution::NotSent,
            (_, true) => Resolution::Verified,
            (Self::Accepted, false) => Resolution::Unverified,
            (Self::Uncertain, false) => Resolution::Uncertain,
            (Self::Refused, false) => Resolution::NotDelivered,
        }
    }
}

pub(crate) fn unverified_error() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "Selection was delivered but its effect could not be verified",
    )
    .with_disposition(DeliverySemantics::delivered_unverified())
    .with_suggestion("Inspect the selection before deciding whether to act again.")
}

#[cfg(target_os = "macos")]
pub(crate) fn write_and_read_back(
    element: &crate::tree::AXElement,
    attribute: &str,
    value: core_foundation::base::CFTypeRef,
    deadline: agent_desktop_core::Deadline,
    shown: impl Fn(Duration) -> bool,
) -> Result<agent_desktop_core::DeliveryOutcome, AdapterError> {
    use agent_desktop_core::{DeliveryObservation, DeliveryOutcome};
    use core_foundation::base::TCFType;
    let cf_attr = core_foundation::string::CFString::new(attribute);
    let error = crate::tree::properties::ax_ipc::set_attribute_value(
        element,
        cf_attr.as_concrete_TypeRef(),
        value,
        deadline,
    )?;
    let classified = crate::actions::ax_mutation::classify_result(
        element,
        attribute,
        "AXUIElementSetAttributeValue",
        error,
    );
    let code = WriteCode::from_ax(error);
    let Some(budget) = code.readback_budget() else {
        return classified.map(|_| DeliveryOutcome::NotDelivered);
    };
    match code.resolve(shown(budget)) {
        Resolution::Verified => Ok(DeliveryOutcome::Delivered(DeliveryObservation::Verified)),
        Resolution::NotDelivered => Ok(DeliveryOutcome::NotDelivered),
        Resolution::Unverified => Err(unverified_error()),
        Resolution::Uncertain | Resolution::NotSent => {
            classified.map(|_| DeliveryOutcome::NotDelivered)
        }
    }
}

#[cfg(test)]
#[path = "selection_write_tests.rs"]
mod tests;
