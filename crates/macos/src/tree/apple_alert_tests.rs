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
