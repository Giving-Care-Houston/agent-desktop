use crate::actions::activation_effect;
use crate::actions::activation_sheet::OwnedSheet;
use crate::tree::AXElement;
use agent_desktop_core::{Deadline, DeliveryObservation, EffectWitness};

/// What the adapter recorded before it performed an action, so a later read
/// can tell whether the action reached the application: the target's own
/// effect witness, and for `AXOpen` the sheet that encloses the target.
pub(crate) struct ActivationState {
    witness: Option<EffectWitness>,
    sheet: Option<OwnedSheet>,
}

impl ActivationState {
    pub(crate) fn capture(element: &AXElement, action: &str, deadline: Deadline) -> Self {
        Self {
            witness: activation_effect::focus_state(element, deadline),
            sheet: OwnedSheet::capture(element, action, deadline),
        }
    }

    /// A sheet read as gone from its owning window is a strong observation:
    /// the action removed the surface that held its own target.
    pub(crate) fn changed_now(
        &self,
        element: &AXElement,
        deadline: Deadline,
    ) -> Option<DeliveryObservation> {
        if self
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.closed(deadline))
        {
            return Some(DeliveryObservation::Verified);
        }
        activation_effect::changed_now(&self.witness, element, deadline)
    }

    pub(crate) fn settled_change(
        &self,
        element: &AXElement,
        deadline: Deadline,
    ) -> Option<DeliveryObservation> {
        activation_effect::settled_within(
            self.witness.is_some() || self.sheet.is_some(),
            deadline,
            |slice| self.changed_now(element, slice),
        )
    }
}
