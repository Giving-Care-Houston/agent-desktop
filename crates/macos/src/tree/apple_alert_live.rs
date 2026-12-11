//! Live half of `apple_alert`: finds the drawing processes, reads their windows into `AlertNode`
//! trees and presses Allow on Apple's own sign-in request. Mirrors apple_dialog_ax.py's `_windows`,
//! `_text` and `press`.

use agent_desktop_core::{AdapterError, Deadline};
use core_foundation::base::TCFType;
use core_foundation::string::CFString;

use super::{AlertNode, AppleAlert, MAX_DEPTH, classify};
use crate::tree::{AXElement, element_for_pid, surface_read};

/// The processes that draw Apple's sign-in alerts (strings from AuthKit.framework, macOS 27).
const DRAWING_PROCESSES: [&str; 2] = ["UserNotificationCenter", "AuthKitUIMacService"];
const READ_TIMEOUT_MS: u64 = 5_000;

/// One open window of a drawing process: `index` counts from 1 among that process's windows.
pub(crate) struct OpenAlert {
    pub(crate) pid: i32,
    pub(crate) index: usize,
    pub(crate) node: AlertNode,
    element: AXElement,
}

fn pids_named(name: &str) -> Vec<i32> {
    std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", name])
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .filter_map(|pid| pid.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn read_node(
    element: &AXElement,
    depth: usize,
    deadline: Deadline,
) -> Result<AlertNode, AdapterError> {
    let role = surface_read::string(element, "AXRole", deadline)?.unwrap_or_default();
    let label = match role.as_str() {
        "AXStaticText" => surface_read::string(element, "AXValue", deadline)?,
        "AXButton" => surface_read::string(element, "AXTitle", deadline)?,
        _ => None,
    };
    let mut children = Vec::new();
    if depth < MAX_DEPTH {
        for child in surface_read::elements(element, "AXChildren", deadline)? {
            children.push(read_node(&child, depth + 1, deadline)?);
        }
    }
    Ok(AlertNode {
        role,
        label: label.unwrap_or_default(),
        children,
    })
}

/// Every window the drawing processes show right now, read from the application's `AXChildren`
/// (their `AXWindows` list leaves these windows out).
pub(crate) fn open_alerts() -> Result<Vec<OpenAlert>, AdapterError> {
    let deadline = Deadline::after(READ_TIMEOUT_MS)?;
    let mut alerts = Vec::new();
    for pid in DRAWING_PROCESSES.iter().flat_map(|name| pids_named(name)) {
        let app = element_for_pid(pid);
        let mut index = 0;
        for child in surface_read::elements(&app, "AXChildren", deadline)? {
            if surface_read::string(&child, "AXRole", deadline)?.as_deref() != Some("AXWindow") {
                continue;
            }
            index += 1;
            let node = read_node(&child, 0, deadline)?;
            alerts.push(OpenAlert {
                pid,
                index,
                node,
                element: child,
            });
        }
    }
    Ok(alerts)
}

fn allow_button(
    element: &AXElement,
    depth: usize,
    deadline: Deadline,
) -> Result<Option<AXElement>, AdapterError> {
    let role = surface_read::string(element, "AXRole", deadline)?;
    if role.as_deref() == Some("AXButton")
        && surface_read::string(element, "AXTitle", deadline)?.as_deref() == Some("Allow")
    {
        return Ok(Some(element.clone()));
    }
    if depth < MAX_DEPTH {
        for child in surface_read::elements(element, "AXChildren", deadline)? {
            if let Some(found) = allow_button(&child, depth + 1, deadline)? {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

/// Why `press_allow` did or did not press.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PressOutcome {
    Pressed,
    /// The window is gone, or it is not Apple's own sign-in request.
    NotAppleSignIn,
    /// AXPress answered with this AX error code.
    Failed(i32),
}

/// Presses Allow on window `index` of `pid`, only after reading it again and finding Apple's
/// sign-in request there.
pub(crate) fn press_allow(pid: i32, index: usize) -> Result<PressOutcome, AdapterError> {
    let Some(alert) = open_alerts()?
        .into_iter()
        .find(|alert| alert.pid == pid && alert.index == index)
    else {
        return Ok(PressOutcome::NotAppleSignIn);
    };
    if classify(&alert.node) != Some(AppleAlert::SignInRequest) {
        return Ok(PressOutcome::NotAppleSignIn);
    }
    let deadline = Deadline::after(READ_TIMEOUT_MS)?;
    let Some(button) = allow_button(&alert.element, 0, deadline)? else {
        return Ok(PressOutcome::NotAppleSignIn);
    };
    let action = CFString::new("AXPress");
    let error = crate::tree::properties::ax_ipc::perform_action(
        &button,
        action.as_concrete_TypeRef(),
        deadline,
    )?;
    Ok(if error == 0 {
        PressOutcome::Pressed
    } else {
        PressOutcome::Failed(error)
    })
}

const USAGE: &str = "usage: agent-desktop-apple-alert read | code | press PID N
  read          one \"@@window<TAB>pid<TAB>index\" line per window, then its text (same as apple_dialog_ax.py)
  code          the six digits of Apple's open verification-code alert; exit 1 when none is open
  press PID N   presses Allow on window N of PID, only if it is Apple's own sign-in request";

/// The `agent-desktop-apple-alert` command. Returns the process exit code.
pub fn entry(args: &[String]) -> i32 {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["read"] => open_alerts().map(|alerts| {
            for alert in alerts {
                println!(
                    "@@window\t{}\t{}\n{}",
                    alert.pid,
                    alert.index,
                    super::alert_text(&alert.node)
                );
            }
            0
        }),
        ["code"] => open_alerts().map(|alerts| {
            match alerts.iter().find_map(|alert| match classify(&alert.node) {
                Some(AppleAlert::Code(code)) => Some(code),
                _ => None,
            }) {
                Some(code) => {
                    println!("{code}");
                    0
                }
                None => {
                    println!("no Apple verification-code alert is open");
                    1
                }
            }
        }),
        ["press", pid, index] => match (pid.parse(), index.parse()) {
            (Ok(pid), Ok(index)) => press_allow(pid, index).map(|outcome| match outcome {
                PressOutcome::Pressed => {
                    println!("pressed");
                    0
                }
                PressOutcome::NotAppleSignIn => {
                    println!("not pressed: that alert is gone or is not Apple's sign-in request");
                    1
                }
                PressOutcome::Failed(error) => {
                    println!("not pressed: AXPress failed with AX error {error}");
                    1
                }
            }),
            _ => Ok(usage()),
        },
        _ => Ok(usage()),
    };
    result.unwrap_or_else(|error| {
        eprintln!("error: {error}");
        2
    })
}

fn usage() -> i32 {
    eprintln!("{USAGE}");
    2
}
