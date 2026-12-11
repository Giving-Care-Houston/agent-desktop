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
/// The sign-in request's body starts with one of these ("to a device near <place>" follows).
const SIGN_IN_BODIES: [&str; 2] = [
    "your apple account is being used to sign in",
    "your apple id is being used to sign in",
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

/// The Apple alert this window is, or None for any other alert. A sign-in request must have
/// Apple's exact layout (AuthKit.framework strings): the title as the first text, the "being used
/// to sign in" body as the only other text, and exactly the buttons "Don't Allow" and "Allow".
/// Anything else, even with the same title and an Allow button, is never answered.
pub(crate) fn classify(window: &AlertNode) -> Option<AppleAlert> {
    let text = alert_text(window).replace('\u{a0}', " ");
    let lower = text.to_lowercase();
    if CODE_TITLES.iter().any(|title| lower.contains(title)) {
        if let Some(code) = six_digit_code(&text) {
            return Some(AppleAlert::Code(code));
        }
    }
    is_sign_in_request(window).then_some(AppleAlert::SignInRequest)
}

/// Lowercased, with no-break spaces and curly apostrophes made plain, as AuthKit writes them.
fn plain(label: &str) -> String {
    label
        .replace('\u{a0}', " ")
        .replace('\u{2019}', "'")
        .trim()
        .to_lowercase()
}

/// Reads the window's static texts and button titles straight from the tree (never from the
/// joined text, so a static text can't pose as a button).
fn texts_and_buttons(
    node: &AlertNode,
    depth: usize,
    texts: &mut Vec<String>,
    buttons: &mut Vec<String>,
) {
    match node.role.as_str() {
        "AXStaticText" => texts.push(plain(&node.label)),
        "AXButton" => buttons.push(plain(&node.label)),
        _ => {}
    }
    if depth < MAX_DEPTH {
        for child in &node.children {
            texts_and_buttons(child, depth + 1, texts, buttons);
        }
    }
}

fn is_sign_in_request(window: &AlertNode) -> bool {
    let (mut texts, mut buttons) = (Vec::new(), Vec::new());
    texts_and_buttons(window, 0, &mut texts, &mut buttons);
    buttons.sort();
    let layout_ok = match texts.as_slice() {
        [title, body] => {
            SIGN_IN_TITLES.contains(&title.as_str())
                && SIGN_IN_BODIES.iter().any(|start| body.starts_with(start))
        }
        _ => false,
    };
    layout_ok && buttons == ["allow", "don't allow"]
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

use agent_desktop_core::AdapterError;

/// What `press` needs from the screen. The live Accessibility side implements it; tests fake it.
pub(crate) trait AlertDesk {
    /// One window; `==` means the very same window, not one that looks the same.
    type Window: PartialEq;
    /// The windows `pid` shows now, in order, each with its text.
    fn windows(&self, pid: i32) -> Result<Vec<(Self::Window, AlertNode)>, AdapterError>;
    /// True only when `pid` runs Apple's own signed alert program.
    fn drawn_by_apple(&self, pid: i32) -> Result<bool, AdapterError>;
    /// Presses the Allow button that was read in `window`; returns the AX error code (0 = sent).
    fn press_allow(&self, window: &Self::Window) -> Result<i32, AdapterError>;
}

/// Why `press_sign_in` did or did not press.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PressOutcome {
    /// Allow was pressed and a read afterwards no longer finds that window.
    Confirmed,
    /// AXPress was sent, but the same window still shows, or the read afterwards failed
    /// (`read_error`); the caller reads again before retrying.
    Unconfirmed {
        ax_error: i32,
        read_error: Option<String>,
    },
    /// The drawing program is not Apple's, the window is gone, or it is not Apple's own sign-in
    /// request: nothing was pressed.
    NotAppleSignIn,
    /// AXPress refused with this AX error code: nothing was pressed.
    Refused(i32),
}

/// kAXErrorCannotComplete: AXPress often answers this while the alert closes, so it counts as sent.
const AX_ERROR_CANNOT_COMPLETE: i32 = -25204;

/// Presses Allow on window `index` (from 1) of `pid`, only when `pid` is Apple's own signed alert
/// program and that window, read again now, is Apple's sign-in request. Afterwards it looks for
/// the very same window, so another window closing and shifting the numbers can't fake a close.
pub(crate) fn press_sign_in<D: AlertDesk>(
    desk: &D,
    pid: i32,
    index: usize,
) -> Result<PressOutcome, AdapterError> {
    if !desk.drawn_by_apple(pid)? {
        return Ok(PressOutcome::NotAppleSignIn);
    }
    let target = index
        .checked_sub(1)
        .and_then(|i| desk.windows(pid).map(|w| w.into_iter().nth(i)).transpose())
        .transpose()?;
    let Some((window, node)) = target else {
        return Ok(PressOutcome::NotAppleSignIn);
    };
    if classify(&node) != Some(AppleAlert::SignInRequest) {
        return Ok(PressOutcome::NotAppleSignIn);
    }
    let ax_error = desk.press_allow(&window)?;
    if ax_error != 0 && ax_error != AX_ERROR_CANNOT_COMPLETE {
        return Ok(PressOutcome::Refused(ax_error));
    }
    Ok(match desk.windows(pid) {
        Ok(after) if after.iter().any(|(w, _)| *w == window) => PressOutcome::Unconfirmed {
            ax_error,
            read_error: None,
        },
        Ok(_) => PressOutcome::Confirmed,
        Err(error) => PressOutcome::Unconfirmed {
            ax_error,
            read_error: Some(error.to_string()),
        },
    })
}

#[cfg(target_os = "macos")]
#[path = "apple_alert_live.rs"]
pub(crate) mod live;

#[cfg(test)]
#[path = "apple_alert_tests.rs"]
mod tests;
