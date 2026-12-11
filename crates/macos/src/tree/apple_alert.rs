//! Apple's own sign-in pop-ups (the verification-code alert and the "Sign in Requested" alert).
//!
//! GCH fork addition, ported from chief-of-staff `bin/apple_dialog_ax.py`. These pop-ups are drawn by an
//! agent process that lists its windows only under the application's `AXChildren`, and they carry no
//! alert subrole, so `snapshot --surface alert` (`surfaces::alert_for_pid`) never finds them. This
//! module reads them the way the Python script does: every `AXWindow` child of the drawing process,
//! its static text and button titles six levels deep.
//!
//! Read-only by default. The one action, pressing "Allow", runs only on Apple's own sign-in request,
//! re-read and re-classified at press time; any other alert with an Allow button is left alone.
//! This is app-specific by design, so it lives outside the shared adapter paths upstream's
//! AGENTS.md keeps application-agnostic.

/// One element of an alert window: its role and the text it shows (a static text's value or a
/// button's title), with its children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlertNode {
    pub(crate) role: String,
    pub(crate) label: String,
    pub(crate) children: Vec<AlertNode>,
}

/// What an Apple alert asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppleAlert {
    /// The verification-code alert, with its six digits.
    Code(String),
    /// Apple's own "Sign in Requested" alert, which shows an Allow button.
    SignInRequest,
}

/// How deep below the window the text is read, as in apple_dialog_ax.py.
const MAX_DEPTH: usize = 6;
/// Titles from AuthKit.framework's Localizable.loctable (macOS 27); "Apple ID" before the rebrand.
const CODE_TITLES: [&str; 2] = [
    "apple account verification code",
    "apple id verification code",
];
/// Sign-in request titles, from the same table.
const SIGN_IN_TITLES: [&str; 2] = [
    "apple account sign in requested",
    "apple id sign in requested",
];

/// One line per static text and one "[button] <title>" line per button, in tree order.
pub(crate) fn alert_text(window: &AlertNode) -> String {
    let mut lines = Vec::new();
    collect_lines(window, 0, &mut lines);
    lines.join("\n")
}

fn collect_lines(node: &AlertNode, depth: usize, lines: &mut Vec<String>) {
    match node.role.as_str() {
        "AXStaticText" => lines.push(node.label.clone()),
        "AXButton" => lines.push(format!("[button] {}", node.label)),
        _ => {}
    }
    if depth < MAX_DEPTH {
        for child in &node.children {
            collect_lines(child, depth + 1, lines);
        }
    }
}

fn has_button(node: &AlertNode, title: &str, depth: usize) -> bool {
    (node.role == "AXButton" && node.label == title)
        || (depth < MAX_DEPTH
            && node
                .children
                .iter()
                .any(|c| has_button(c, title, depth + 1)))
}

/// The Apple alert this window is, or None for any other alert. A sign-in request must open with
/// Apple's exact title, so another alert that only mentions it in its text is never answered.
pub(crate) fn classify(window: &AlertNode) -> Option<AppleAlert> {
    let text = alert_text(window);
    let lower = text.to_lowercase();
    if CODE_TITLES.iter().any(|title| lower.contains(title)) {
        if let Some(code) = six_digit_code(&text) {
            return Some(AppleAlert::Code(code));
        }
    }
    let first_line = text.lines().next().unwrap_or("").trim().to_lowercase();
    if SIGN_IN_TITLES.contains(&first_line.as_str()) && has_button(window, "Allow", 0) {
        return Some(AppleAlert::SignInRequest);
    }
    None
}

/// The first "123456" or "123 456" that is not part of a longer digit run.
fn six_digit_code(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    (0..chars.len()).find_map(|start| {
        if (start > 0 && digit(start - 1)) || !(0..3).all(|k| digit(start + k)) {
            return None;
        }
        let second = if chars.get(start + 3) == Some(&' ') {
            start + 4
        } else {
            start + 3
        };
        if !(0..3).all(|k| digit(second + k)) || digit(second + 3) {
            return None;
        }
        let first: String = chars[start..start + 3].iter().collect();
        let rest: String = chars[second..second + 3].iter().collect();
        Some(first + &rest)
    })
}

#[cfg(target_os = "macos")]
#[path = "apple_alert_live.rs"]
pub(crate) mod live;

#[cfg(test)]
#[path = "apple_alert_tests.rs"]
mod tests;
