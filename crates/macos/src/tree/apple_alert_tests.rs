use super::{AlertNode, AppleAlert, alert_text, classify};

fn node(role: &str, label: &str, children: Vec<AlertNode>) -> AlertNode {
    AlertNode {
        role: role.into(),
        label: label.into(),
        children,
    }
}

fn text(label: &str) -> AlertNode {
    node("AXStaticText", label, Vec::new())
}

fn button(title: &str) -> AlertNode {
    node("AXButton", title, Vec::new())
}

/// The window the drawing process shows, with the text and buttons one group deep,
/// the way the Accessibility tree nests them.
fn window(children: Vec<AlertNode>) -> AlertNode {
    node("AXWindow", "", vec![node("AXGroup", "", children)])
}

fn code_alert() -> AlertNode {
    window(vec![
        text("Apple Account Verification Code"),
        text("Enter this verification code on your other device to sign in: 482 913"),
        button("Done"),
    ])
}

fn sign_in_request() -> AlertNode {
    window(vec![
        text("Apple Account Sign in Requested"),
        text("Your Apple Account is being used to sign in to a device near Houston, TX."),
        button("Don't Allow"),
        button("Allow"),
    ])
}

fn crash_report() -> AlertNode {
    window(vec![
        text("Finder quit unexpectedly."),
        text("Click Reopen to open the application again. Report 123 456 was saved."),
        button("Ignore"),
        button("Report..."),
        button("Reopen"),
    ])
}

fn unrelated_allow() -> AlertNode {
    window(vec![
        text("\u{201c}Zoom\u{201d} would like to access the camera."),
        button("Don't Allow"),
        button("Allow"),
    ])
}

#[test]
fn alert_text_lists_static_text_and_buttons_in_tree_order() {
    assert_eq!(
        alert_text(&sign_in_request()),
        "Apple Account Sign in Requested\n\
         Your Apple Account is being used to sign in to a device near Houston, TX.\n\
         [button] Don't Allow\n\
         [button] Allow"
    );
}

#[test]
fn code_alert_returns_the_six_digits() {
    assert_eq!(
        classify(&code_alert()),
        Some(AppleAlert::Code("482913".into()))
    );
}

#[test]
fn code_without_the_space_and_the_old_apple_id_title_still_read() {
    let old = window(vec![
        text("Apple ID Verification Code"),
        text("Your code is 104227."),
    ]);
    assert_eq!(classify(&old), Some(AppleAlert::Code("104227".into())));
}

#[test]
fn longer_digit_runs_are_not_a_code() {
    let alert = window(vec![
        text("Apple Account Verification Code"),
        text("Reference 1234567"),
    ]);
    assert_eq!(classify(&alert), None);
}

#[test]
fn apple_sign_in_request_is_the_only_alert_that_may_be_allowed() {
    assert_eq!(
        classify(&sign_in_request()),
        Some(AppleAlert::SignInRequest)
    );
}

#[test]
fn crash_report_is_left_alone_even_with_six_digits() {
    assert_eq!(classify(&crash_report()), None);
}

#[test]
fn an_allow_button_on_any_other_alert_is_left_alone() {
    assert_eq!(classify(&unrelated_allow()), None);
}

#[test]
fn sign_in_title_without_an_allow_button_is_not_answered() {
    let alert = window(vec![text("Apple Account Sign in Requested"), button("OK")]);
    assert_eq!(classify(&alert), None);
}

#[test]
fn title_text_in_the_body_of_another_alert_does_not_count_as_a_button() {
    let alert = window(vec![
        text("Apple Account Sign in Requested"),
        text("[button] Allow"),
    ]);
    assert_eq!(classify(&alert), None);
}

#[test]
fn text_deeper_than_six_levels_is_not_read() {
    let mut deep = text("Apple Account Verification Code 111 222");
    for _ in 0..7 {
        deep = node("AXGroup", "", vec![deep]);
    }
    assert_eq!(alert_text(&node("AXWindow", "", vec![deep])), "");
}

#[test]
fn another_alert_quoting_the_sign_in_title_with_an_allow_button_is_left_alone() {
    let alert = window(vec![
        text("Helper would like to continue"),
        text("Apple Account Sign in Requested"),
        button("Allow"),
    ]);
    assert_eq!(classify(&alert), None);
}

use super::{AlertDesk, PressOutcome, press_sign_in};
use agent_desktop_core::AdapterError;
use std::cell::{Cell, RefCell};

/// A fake screen: `before` is what a read shows until Allow is pressed, `after` what it shows
/// once pressed (Err = the read fails). Windows are (identity, tree) pairs.
struct FakeDesk {
    apple_signed: bool,
    before: Vec<(u32, AlertNode)>,
    after: Result<Vec<(u32, AlertNode)>, String>,
    pressed: Cell<Option<u32>>,
    reads: RefCell<usize>,
}

impl FakeDesk {
    fn new(before: Vec<(u32, AlertNode)>, after: Result<Vec<(u32, AlertNode)>, String>) -> Self {
        FakeDesk {
            apple_signed: true,
            before,
            after,
            pressed: Cell::new(None),
            reads: RefCell::new(0),
        }
    }
}

impl AlertDesk for FakeDesk {
    type Window = u32;
    fn windows(&self, _pid: i32) -> Result<Vec<(u32, AlertNode)>, AdapterError> {
        *self.reads.borrow_mut() += 1;
        if self.pressed.get().is_none() {
            return Ok(self.before.clone());
        }
        self.after.clone().map_err(AdapterError::internal)
    }
    fn drawn_by_apple(&self, _pid: i32) -> Result<bool, AdapterError> {
        Ok(self.apple_signed)
    }
    fn press_allow(&self, window: &u32) -> Result<i32, AdapterError> {
        self.pressed.set(Some(*window));
        Ok(0)
    }
}

#[test]
fn press_keeps_the_unconfirmed_state_when_the_read_after_the_press_fails() {
    let desk = FakeDesk::new(
        vec![(7, sign_in_request())],
        Err("AX read failed: cannot complete".into()),
    );
    let outcome =
        press_sign_in(&desk, 501, 1).expect("a failed check after a sent press is not an error");
    assert_eq!(desk.pressed.get(), Some(7));
    assert!(
        matches!(
            outcome,
            PressOutcome::Unconfirmed {
                ax_error: 0,
                read_error: Some(_)
            }
        ),
        "got {outcome:?}"
    );
}

/// The sign-in request is window 2; while Allow is pressed, window 1 closes, so the still-open
/// request is now window 1. It is the same window, so the press is not confirmed.
#[test]
fn press_confirms_by_window_identity_not_by_index() {
    let desk = FakeDesk::new(
        vec![(3, unrelated_allow()), (9, sign_in_request())],
        Ok(vec![(9, sign_in_request())]),
    );
    let outcome = press_sign_in(&desk, 501, 2).unwrap();
    assert_eq!(desk.pressed.get(), Some(9));
    assert!(
        matches!(
            outcome,
            PressOutcome::Unconfirmed {
                read_error: None,
                ..
            }
        ),
        "got {outcome:?}"
    );
    let gone = FakeDesk::new(
        vec![(3, unrelated_allow()), (9, sign_in_request())],
        Ok(vec![(3, unrelated_allow())]),
    );
    assert_eq!(
        press_sign_in(&gone, 501, 2).unwrap(),
        PressOutcome::Confirmed
    );
}

/// A lookalike with the same exact title and an Allow button, but not Apple's layout (a different
/// body and an extra button), and Apple's exact layout drawn by a program that is not Apple's own
/// signed binary: neither is pressed.
#[test]
fn a_spoofed_sign_in_request_is_never_pressed() {
    let lookalike = window(vec![
        text("Apple Account Sign in Requested"),
        text("Click Allow to keep your account safe."),
        button("Cancel"),
        button("Don't Allow"),
        button("Allow"),
    ]);
    assert_eq!(classify(&lookalike), None);
    let desk = FakeDesk::new(vec![(1, lookalike)], Ok(Vec::new()));
    assert_eq!(
        press_sign_in(&desk, 501, 1).unwrap(),
        PressOutcome::NotAppleSignIn
    );
    assert_eq!(desk.pressed.get(), None);

    let mut unsigned = FakeDesk::new(vec![(1, sign_in_request())], Ok(Vec::new()));
    unsigned.apple_signed = false;
    assert_eq!(
        press_sign_in(&unsigned, 501, 1).unwrap(),
        PressOutcome::NotAppleSignIn
    );
    assert_eq!(unsigned.pressed.get(), None);
}

/// AuthKit's strings write "Apple\u{a0}Account" with a no-break space.
#[test]
fn apple_titles_with_a_no_break_space_still_read() {
    let code = window(vec![
        text("Apple\u{a0}Account Verification Code"),
        text("Enter this verification code on your other device to sign in. 482 913"),
    ]);
    assert_eq!(classify(&code), Some(AppleAlert::Code("482913".into())));
    let request = window(vec![
        text("Apple\u{a0}Account Sign in Requested"),
        text("Your Apple\u{a0}Account is being used to sign in to a Mac near Houston, TX."),
        button("Don\u{2019}t Allow"),
        button("Allow"),
    ]);
    assert_eq!(classify(&request), Some(AppleAlert::SignInRequest));
}

#[cfg(target_os = "macos")]
#[test]
fn only_apples_own_alert_program_passes_the_signature_check() {
    use super::live::signed_by_apple;
    assert!(
        !signed_by_apple(std::process::id() as i32),
        "this test binary is not Apple's"
    );
    assert!(
        !signed_by_apple(1),
        "launchd is Apple's, but not an alert program"
    );
    let out = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", "UserNotificationCenter"])
        .output()
        .unwrap();
    match out.status.code() {
        Some(0) => {
            let pid = String::from_utf8_lossy(&out.stdout);
            let pid = pid.split_whitespace().next().unwrap();
            assert!(signed_by_apple(pid.parse().unwrap()));
        }
        Some(1) => eprintln!("UserNotificationCenter is not running; positive check skipped"),
        _ => panic!("pgrep could not list processes: {out:?}"),
    }
}
