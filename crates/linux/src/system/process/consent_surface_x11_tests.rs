use agent_desktop_core::{
    Action, ActionRequest, DragParams, InteractionLease, KeyCombo, MouseButton, MouseEvent,
    MouseEventKind, NativeHandle, Point,
};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, PropMode};
use x11rb::wrapper::ConnectionExt;

use super::refuse_consent_surface_at;
use super::tests::{own_backend_name, refused};
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};
use crate::system::x11::seam::Seam;
use crate::tree::test_support::atspi_seam::{AtspiSeam, Scene, drive};

const TEST: &str = "system::process::consent_surface::x11_tests::";

/// An X11 display whose one window, at 0,0 and 200x150, is listed, stacked
/// and active, and is owned by this process, which also owns a portal backend
/// name on the session bus of the child that runs the check.
pub(super) fn consent_window(
    seam: &AtspiSeam,
) -> ((zbus::Connection, Seam), Vec<(String, String)>) {
    let (owner, _) = own_backend_name(seam);
    let display = Seam::start();
    display.declare_manager();
    let window = display.window(std::process::id());
    for name in [
        "_NET_CLIENT_LIST",
        "_NET_CLIENT_LIST_STACKING",
        "_NET_ACTIVE_WINDOW",
    ] {
        display
            .connection
            .change_property32(
                PropMode::REPLACE,
                display.root,
                display.atom(name),
                AtomEnum::WINDOW,
                &[window],
            )
            .expect("published");
    }
    display.connection.flush().expect("flushed");
    let variable = ("DISPLAY".to_owned(), display.server.display.clone());
    ((owner, display), vec![variable])
}

pub(super) fn x11(scene: &Scene) -> SessionCapabilities {
    SessionCapabilities::for_test(DesktopTransport::X11Native(scene.variable("DISPLAY")), None)
}

pub(super) fn lease(scene: &Scene) -> InteractionLease {
    InteractionLease::guarded(scene.deadline(), ()).expect("a lease")
}

const ON_DIALOG: Point = Point { x: 50.0, y: 50.0 };
const BESIDE: Point = Point { x: 400.0, y: 300.0 };

#[test]
fn a_targetless_press_into_a_focused_consent_dialog_is_refused() {
    drive(
        &format!("{TEST}a_targetless_press_into_a_focused_consent_dialog_is_refused"),
        &[],
        consent_window,
        |scene: &Scene| {
            let press = Action::PressKey(KeyCombo {
                key: "return".to_owned(),
                modifiers: Vec::new(),
            });
            refused(
                crate::actions::execute_action(
                    &scene.bus,
                    crate::actions::call::test_caps(),
                    &NativeHandle::null(),
                    ActionRequest::headless(press),
                    &lease(scene),
                )
                .expect_err("keys for a focused consent dialog are refused"),
            );
        },
    );
}

#[test]
fn a_coordinate_click_or_wheel_on_a_consent_dialog_is_refused_and_beside_it_is_not() {
    drive(
        &format!(
            "{TEST}a_coordinate_click_or_wheel_on_a_consent_dialog_is_refused_and_beside_it_is_not"
        ),
        &[],
        consent_window,
        |scene: &Scene| {
            let caps = x11(scene);
            for kind in [
                MouseEventKind::Click { count: 1 },
                MouseEventKind::Wheel {
                    delta_x: 0.0,
                    delta_y: 3.0,
                },
            ] {
                let event = MouseEvent {
                    kind,
                    point: ON_DIALOG,
                    button: MouseButton::Left,
                    modifiers: Vec::new(),
                };
                refused(
                    crate::input::deliver::mouse_event(&caps, &event, &lease(scene))
                        .expect_err("pointer input on a consent dialog is refused"),
                );
            }
            refuse_consent_surface_at(&caps, &[&BESIDE], scene.deadline())
                .expect("a point beside the dialog is not on it");
        },
    );
}

#[test]
fn a_drag_that_ends_on_a_consent_dialog_is_refused() {
    drive(
        &format!("{TEST}a_drag_that_ends_on_a_consent_dialog_is_refused"),
        &[],
        consent_window,
        |scene: &Scene| {
            let drag = DragParams {
                from: BESIDE,
                to: ON_DIALOG,
                duration_ms: None,
                drop_delay_ms: None,
            };
            refused(
                crate::input::deliver::drag(&x11(scene), &drag, &lease(scene))
                    .expect_err("a drop on a consent dialog is refused"),
            );
        },
    );
}
