use crate::system::x11::stacking::types::StackingSnapshot;
use std::{cell::RefCell, sync::Arc, time::Duration};

use agent_desktop_core::{AdapterError, Deadline, SignalFilter, WaitWakeup, WindowInfo};

use super::focus_window::FocusWorld;
use crate::system::bus::bus_deadline::within;
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::focus::focus_frame_view::FrameView;
use crate::system::focus::restore_minimized::{self, Lifted};
use crate::system::menu::menu_focus;
use crate::system::menu::overview::overview_open;
use crate::system::process::process_lookup::Lookup;
use crate::system::process::{proc_stat, process_facts};
use crate::system::window::native_correlation::NativeCorrelation;
use crate::system::window::surface_read::read_surface;
use crate::system::window::surface_share::{forget_shared, remember_surface};
use crate::system::window::surface_state::{SurfaceState, frame_state};
use crate::system::x11::control::ActivateError;
use crate::system::x11::control::ControlError;
use crate::system::x11::control::activate::active_window_within;
use crate::system::x11::control::control_send::activate_window;
use crate::system::x11::stacking::types::StackingSource;
use crate::system::x11::{ClientList, DisplayReader, X11Read};
use crate::system::{SharedBus, bus::window_id};
use crate::tree::surfaces::top_level::is_dialog_role;
use crate::tree::vocabulary::state_bits::{ACTIVE, StateBits};
use crate::tree::{AtspiElement, list_children, read_node};

#[path = "focus_send.rs"]
pub(in crate::system) mod focus_send;

const ACTIVE_READ: Duration = Duration::from_millis(500);
const WAKE_POLL: Duration = Duration::from_millis(100);

/// The live desktop `focus_window` reads and writes: the accessibility bus
/// for the frame and the display server for the window manager.
pub(in crate::system) struct LiveWorld<'a> {
    bus: &'a SharedBus,
    frame: AtspiElement,
    owner: agent_desktop_core::ProcessIdentity,
    deadline: Deadline,
    caps: Arc<SessionCapabilities>,
    wake: RefCell<Option<crate::system::signal::subscription::Subscription>>,
}

impl<'a> LiveWorld<'a> {
    pub(in crate::system) fn new(
        bus: &'a SharedBus,
        win: &WindowInfo,
        caps: Arc<SessionCapabilities>,
        deadline: Deadline,
    ) -> Result<Self, AdapterError> {
        let (bus_name, path) = window_id::decode(&win.id)?;
        Ok(Self {
            bus,
            frame: AtspiElement::new(bus_name, path, win.pid.get()),
            owner: agent_desktop_core::ProcessIdentity::new(
                win.pid,
                win.process_instance.clone().unwrap_or_default(),
            ),
            deadline,
            caps,
            wake: RefCell::new(None),
        })
    }
}

impl FocusWorld for LiveWorld<'_> {
    fn arm_wake(&self) {
        if self.wake.borrow().is_some() {
            return;
        }
        let filter = SignalFilter {
            process: Some(self.owner.clone()),
            ..Default::default()
        };
        *self.wake.borrow_mut() = crate::system::signal::subscription::Subscription::open(
            self.bus,
            &filter,
            self.deadline,
        )
        .ok();
    }

    fn wait_for_change(&self, deadline: Deadline) {
        let deadline = deadline.capped(WAKE_POLL);
        let mut wake = self.wake.borrow_mut();
        if let Some(subscription) = wake.as_mut() {
            if subscription.wait(deadline).is_ok() {
                return;
            }
            *wake = None;
        }
        std::thread::sleep(deadline.remaining());
    }

    fn caps(&self) -> &SessionCapabilities {
        &self.caps
    }

    fn lookup(&self, pid: u32) -> Lookup {
        process_facts::lookup(pid)
    }

    fn frame(&self) -> Result<FrameView, AdapterError> {
        let shared = self.bus.get(self.deadline)?;
        let node = within(self.deadline, async {
            read_node(shared.inner(), &self.frame).await
        })?;
        let state = frame_state(&node.traits.states);
        Ok(FrameView {
            minimized: state.minimized,
            active: state.active,
            modal: state.modal,
            dialog: is_dialog_role(node.traits.role.present()),
        })
    }

    fn surface(&self) -> SurfaceState {
        match read_surface(
            self.bus,
            &self.caps,
            &self.frame,
            Some(&self.owner),
            self.deadline,
        ) {
            Ok(Some((window, state))) => {
                remember_surface(&self.frame, Some((window, state.clone())));
                state
            }
            Ok(None) => SurfaceState::unread(X11Read::Ready(NativeCorrelation::Incomplete)),
            Err(_) => SurfaceState::unread(X11Read::Unavailable),
        }
    }

    fn clients(&self) -> X11Read<ClientList> {
        DisplayReader::new(&self.caps).clients_within(self.deadline)
    }

    fn stacking(&self, client: u32) -> X11Read<StackingSnapshot> {
        DisplayReader::new(&self.caps).read_within(client, self.deadline)
    }

    fn send(&self, client: u32) -> Result<(), ControlError> {
        forget_shared();
        activate_window(&self.caps, client, &self.owner, self.deadline, true)
    }

    fn active(&self) -> Option<u32> {
        active_window_within(&self.caps, ACTIVE_READ)
    }

    fn stopped(&self, pid: u32) -> bool {
        proc_stat::is_stopped(pid)
    }

    fn send_untimed(&self, client: u32) -> Result<(), ControlError> {
        forget_shared();
        activate_window(&self.caps, client, &self.owner, self.deadline, false)
    }

    fn switch_desktop(&self, desktop: u32) -> Result<(), ActivateError> {
        forget_shared();
        focus_send::switch_desktop(&self.caps, desktop, self.deadline)
    }

    fn input_focus_in(&self, client: u32) -> bool {
        focus_send::input_focus_in(&self.caps, client, self.deadline)
    }

    fn menu_open(&self) -> bool {
        menu_focus::open_at(self.bus, &self.frame, self.deadline).unwrap_or(false)
    }

    fn app_frame_active(&self) -> bool {
        let Ok(shared) = self.bus.get(self.deadline) else {
            return false;
        };
        within(self.deadline, async {
            let roots = AtspiElement::new(
                crate::system::REGISTRY_SERVICE,
                crate::system::REGISTRY_ROOT_PATH,
                self.frame.pid(),
            );
            let apps = list_children(shared.inner(), &roots).await?;
            for (bus_name, path) in apps {
                if bus_name != self.frame.bus_name() {
                    continue;
                }
                let app = AtspiElement::new(bus_name.clone(), path, self.frame.pid());
                let Ok(frames) = list_children(shared.inner(), &app).await else {
                    continue;
                };
                for (frame_bus, frame_path) in frames {
                    let frame = AtspiElement::new(frame_bus, frame_path, self.frame.pid());
                    let Ok(node) = read_node(shared.inner(), &frame).await else {
                        continue;
                    };
                    let Some(states) = node.traits.states.present() else {
                        continue;
                    };
                    if StateBits::new(states).has(ACTIVE) {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        })
        .unwrap_or(false)
    }

    fn overview_open(&self) -> Option<bool> {
        overview_open()
    }

    fn modal_over(&self, client: u32) -> Option<String> {
        focus_send::dialog_over(&self.caps, client, self.deadline)
    }

    fn lift(&self, client: u32) -> Result<Lifted, AdapterError> {
        forget_shared();
        restore_minimized::lift(&self.caps, client, &self.owner, self.deadline)
    }
}
