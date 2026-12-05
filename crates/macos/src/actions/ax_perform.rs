use agent_desktop_core::{AdapterError, Deadline};

pub(crate) const MENU_OPEN_LADDER: [&str; 3] = ["AXPress", "AXShowMenu", "AXOpen"];

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use crate::actions::ax_mutation;
    use crate::tree::AXElement;
    use agent_desktop_core::DeliveryOutcome;
    use core_foundation::{base::TCFType, string::CFString};

    /// Decides delivery from what the application did, not what it claimed.
    /// Unadvertised actions are never performed, because a responder can answer
    /// `kAXErrorSuccess` to an action it never published and never ran. Only an
    /// uninformative code needs the settle poll to decide delivery at all; a
    /// reported success is already delivered, so observing it merely upgrades
    /// the report to verified and must not cost the caller a wait.
    pub(crate) fn perform_observed_action(
        el: &AXElement,
        name: &str,
        deadline: Deadline,
    ) -> Result<agent_desktop_core::DeliveryOutcome, AdapterError> {
        use crate::actions::activation_sheet::ActivationState;
        use ax_mutation::PerformSignal;

        if advertises_action(el, name, deadline) == Some(false) {
            return Ok(DeliveryOutcome::NotDelivered);
        }
        let before = ActivationState::capture(el, name, deadline);
        let status_item = name == "AXPress"
            && crate::tree::shell_surface::is_status_item_role(before.role())
            && crate::tree::shell_surface::is_status_item(el, deadline);
        let before_ids = status_item
            .then(|| crate::tree::shell_surface::status_item_surface_ids(el, deadline))
            .flatten();
        let action = CFString::new(name);
        let error = crate::tree::properties::ax_ipc::perform_action(
            el,
            action.as_concrete_TypeRef(),
            deadline,
        )?;
        let signal = match ax_mutation::classify_perform(name, error) {
            Ok(signal) => signal,
            Err(failure)
                if failure.disposition == agent_desktop_core::DeliverySemantics::uncertain() =>
            {
                return ax_mutation::settle_uninformative_perform(
                    name,
                    error,
                    before.settled_change(el, deadline),
                )
                .map_err(|_| failure);
            }
            Err(failure) => return Err(failure),
        };
        match signal {
            PerformSignal::ReportedUnsupported => Ok(DeliveryOutcome::NotDelivered),
            PerformSignal::ReportedDelivered => {
                let observed = before.changed_now(el, deadline);
                let settled = if observed.is_none() && status_item {
                    match before_ids.as_deref() {
                        Some(ids) => settle_status_item(el, ids, deadline),
                        None => before.settled_change(el, deadline),
                    }
                } else {
                    observed
                };
                Ok(DeliveryOutcome::Delivered(settled.unwrap_or(
                    agent_desktop_core::DeliveryObservation::Unverified,
                )))
            }
            PerformSignal::Uninformative => Ok(ax_mutation::unwitnessed_perform_outcome(
                before.settled_change(el, deadline),
            )),
        }
    }

    fn settle_status_item(
        el: &AXElement,
        before: &[String],
        deadline: Deadline,
    ) -> Option<agent_desktop_core::DeliveryObservation> {
        crate::actions::activation_effect::settled_within(true, deadline, |slice| {
            let after = crate::tree::shell_surface::status_item_surface_ids(el, slice)?;
            crate::tree::shell_surface::has_new_surface_id(before, &after)
                .then_some(agent_desktop_core::DeliveryObservation::Verified)
        })
    }

    /// Clicks a status item and waits for its panel, verifying a new surface id.
    pub(crate) fn click_status_item(
        el: &AXElement,
        deadline: Deadline,
        click: impl FnOnce() -> Result<(), AdapterError>,
    ) -> Result<DeliveryOutcome, AdapterError> {
        let before = crate::tree::shell_surface::status_item_surface_ids(el, deadline);
        click()?;
        Ok(DeliveryOutcome::Delivered(
            crate::actions::activation_effect::settled_within(
                before.is_some(),
                deadline,
                |slice| {
                    let after = crate::tree::shell_surface::status_item_surface_ids(el, slice)?;
                    crate::tree::shell_surface::has_new_surface_id(before.as_deref()?, &after)
                        .then_some(agent_desktop_core::DeliveryObservation::Verified)
                },
            )
            .unwrap_or(agent_desktop_core::DeliveryObservation::Unverified),
        ))
    }

    pub(crate) fn advertises_action(
        el: &AXElement,
        name: &str,
        deadline: Deadline,
    ) -> Option<bool> {
        let mut usage = crate::tree::observation_usage::ObservationUsage::with_defaults();
        let read = crate::tree::properties::capabilities::copy_action_names_with_status(
            el, deadline, &mut usage,
        );
        let absent = crate::tree::properties::ax_absence::is_absent_action_error;
        read.value
            .map(|actions| actions.iter().any(|action| action == name))
            .or_else(|| read.error.filter(|error| absent(*error)).map(|_| false))
    }
}

pub(crate) use imp::{advertises_action, click_status_item, perform_observed_action};
