use std::sync::Arc;
use std::time::Duration;

use agent_desktop_core::{
    AdapterError, Deadline, DeliverySemantics, ErrorCode, HitTestResult, InteractionLease,
    MouseButton, Point, Rect,
};
use serde_json::json;

use crate::input::delivery::{Delivery, Gate};
use crate::input::keyboard::keymap::Keymap;
use crate::input::keyboard::keysym_step::KeysymStep;
use crate::input::plan::Plan;
use crate::system::SharedBus;
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::display::session_route::{Intent, Route, input_route};
use crate::tree::AtspiElement;

/// The desktop observations and input used by each physical leg.
pub(crate) trait PhysicalWorld {
    fn route(&self, intent: Intent, deadline: Deadline) -> Result<Route, AdapterError>;
    fn focus_target(&self, element: &AtspiElement, deadline: Deadline) -> Result<(), AdapterError>;
    fn target_focused(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<bool, AdapterError>;
    fn pointer_can_focus(
        &self,
        _element: &AtspiElement,
        _deadline: Deadline,
    ) -> Result<bool, AdapterError> {
        Ok(false)
    }
    fn keymap(&self, deadline: Deadline) -> Result<Keymap, AdapterError>;
    fn frame_active(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Option<bool>, AdapterError>;
    fn bounds(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Option<Rect>, AdapterError>;
    fn validate_pointer(
        &self,
        element: &AtspiElement,
        point: &Point,
        deadline: Deadline,
    ) -> Result<(), AdapterError>;
    fn plan_click(
        &self,
        map: &Keymap,
        at: Point,
        button: &MouseButton,
        count: u32,
    ) -> Result<Plan, AdapterError> {
        crate::input::mouse::pointer_plan::plan_click(map, at, button, count, &[])
    }
    fn send_plans(
        &self,
        plans: Vec<Plan>,
        gate: Gate<'_>,
        deadline: Deadline,
    ) -> Result<Delivery, AdapterError>;
    fn send_keysyms(
        &self,
        chunks: &[Vec<KeysymStep>],
        gate: Gate<'_>,
        deadline: Deadline,
    ) -> Result<Delivery, AdapterError>;
    fn pointer_refusal(&self, what: &'static str) -> AdapterError;
    fn pause(&self, duration: Duration);
}

pub(crate) fn validate_pointer_receiver(
    caps: &Arc<SessionCapabilities>,
    bus: &SharedBus,
    element: &AtspiElement,
    point: &Point,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let _scope = crate::system::window::surface_share::SurfaceScope::open();
    let placed =
        crate::tree::live_read::live_offscreen::pointer_placement(bus, caps, element, deadline);
    crate::input::physical::physical_aim::validate(
        point,
        &placed,
        element.scroll_container().is_some(),
    )?;
    let aimed = crate::system::window::surface_share::aimed_epoch();
    crate::input::physical::physical_aim::require_aimed_epoch(
        aimed.as_ref(),
        placed.transform.as_ref(),
    )?;
    let on_x11 = matches!(
        input_route(caps, Intent::Pointer, deadline),
        Ok(Route::X11(_))
    );
    let verdict =
        if on_x11 && element.frame().is_none() && crate::system::shell::is_shell_element(element) {
            crate::system::shell::hit::hit_test(bus, element, point.clone(), deadline)?
        } else {
            let aimed = aimed.or_else(|| {
                placed
                    .transform
                    .and_then(|t| t.calibration().map(|c| c.epoch()))
            });
            crate::tree::hit_test::pointer_hit_test_in(
                bus,
                caps,
                element,
                point.clone(),
                aimed,
                deadline,
            )?
        };
    match verdict {
        HitTestResult::ReachesTarget => Ok(()),
        HitTestResult::InterceptedBy { role, name, bounds } => Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "Another element intercepts the pointer target",
        )
        .with_details(json!({
            "check": "receives_events",
            "interceptor": { "role": role, "name": name, "bounds": bounds },
            "physical_delivery_started": false,
        }))
        .with_suggestion("Reveal the target and refresh the snapshot before retrying")
        .with_disposition(DeliverySemantics::not_delivered())),
        hit => Err(
            AdapterError::new(ErrorCode::ActionFailed, "Pointer delivery is unproven")
                .with_details(json!({
                    "kind": "pointer_hit_unproven",
                    "hit_test": hit,
                    "physical_delivery_started": false,
                }))
                .with_suggestion("A pointer click on this element cannot be confirmed, and retrying does not change that. Use an action the element advertises (see available_actions in a fresh snapshot), or report the limitation to the user")
                .with_disposition(DeliverySemantics::not_delivered()),
        ),
    }
}

pub(crate) struct LiveWorld<'a> {
    bus: &'a SharedBus,
    lease: &'a InteractionLease,
    caps: Arc<SessionCapabilities>,
}

impl<'a> LiveWorld<'a> {
    pub(crate) fn new(bus: &'a SharedBus, lease: &'a InteractionLease) -> Self {
        Self::with_caps(bus, lease, SessionCapabilities::current())
    }

    pub(crate) fn with_caps(
        bus: &'a SharedBus,
        lease: &'a InteractionLease,
        caps: Arc<SessionCapabilities>,
    ) -> Self {
        Self { bus, lease, caps }
    }
}

impl PhysicalWorld for LiveWorld<'_> {
    fn route(&self, intent: Intent, deadline: Deadline) -> Result<Route, AdapterError> {
        input_route(&self.caps, intent, deadline)
    }

    fn focus_target(&self, element: &AtspiElement, deadline: Deadline) -> Result<(), AdapterError> {
        crate::input::physical::keyboard_focus::grab(self.bus, element, deadline)
    }

    fn target_focused(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<bool, AdapterError> {
        crate::input::physical::keyboard_focus::read(self.bus, element, deadline)
    }

    fn pointer_can_focus(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<bool, AdapterError> {
        crate::input::physical::keyboard_focus::is_editable(self.bus, element, deadline)
    }

    fn keymap(&self, deadline: Deadline) -> Result<Keymap, AdapterError> {
        match self.route(Intent::Keyboard, deadline)? {
            Route::X11(display) => crate::input::x11::session::live_keymap(&display, self.lease),
            _ => Err(self.pointer_refusal("keymap")),
        }
    }

    fn frame_active(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Option<bool>, AdapterError> {
        let Some(frame) = element.frame() else {
            return Ok(None);
        };
        crate::input::physical::frame_active::frame_active(self.bus, frame, deadline)
    }

    fn bounds(
        &self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Option<Rect>, AdapterError> {
        let handle = element.clone().into_native_handle();
        crate::tree::get_element_bounds(self.bus, &self.caps, &handle, deadline)
    }

    fn validate_pointer(
        &self,
        element: &AtspiElement,
        point: &Point,
        deadline: Deadline,
    ) -> Result<(), AdapterError> {
        validate_pointer_receiver(&self.caps, self.bus, element, point, deadline)
    }

    fn send_plans(
        &self,
        plans: Vec<Plan>,
        gate: Gate<'_>,
        _deadline: Deadline,
    ) -> Result<Delivery, AdapterError> {
        crate::input::deliver::send_plans(&self.caps, plans, gate, self.lease)
    }

    fn send_keysyms(
        &self,
        chunks: &[Vec<KeysymStep>],
        gate: Gate<'_>,
        deadline: Deadline,
    ) -> Result<Delivery, AdapterError> {
        crate::input::deliver::send_keysyms(&self.caps, chunks, gate, deadline)
    }

    fn pointer_refusal(&self, what: &'static str) -> AdapterError {
        crate::input::wayland::keysym_send::pointer_refusal(what)
    }

    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
