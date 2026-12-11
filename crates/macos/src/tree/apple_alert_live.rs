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
}

/// `pgrep -x name`; exit 1 is "no such process", any other failure is an error, never an empty list.
fn pids_named(name: &str) -> Result<Vec<i32>, AdapterError> {
    let out = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", name])
        .output()
        .map_err(|error| AdapterError::internal(format!("pgrep could not run: {error}")))?;
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .collect()),
        Some(1) => Ok(Vec::new()),
        _ => Err(AdapterError::internal(format!(
            "pgrep could not list processes: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))),
    }
}

/// Every `AXWindow` child of every drawing process, as (pid, index, window). The application's
/// `AXWindows` list leaves these windows out, so they are read from `AXChildren`.
fn drawing_windows(deadline: Deadline) -> Result<Vec<(i32, usize, AXElement)>, AdapterError> {
    let mut windows = Vec::new();
    for name in DRAWING_PROCESSES {
        for pid in pids_named(name)? {
            let app = element_for_pid(pid);
            let mut index = 0;
            for child in surface_read::elements(&app, "AXChildren", deadline)? {
                if surface_read::string(&child, "AXRole", deadline)?.as_deref() == Some("AXWindow")
                {
                    index += 1;
                    windows.push((pid, index, child));
                }
            }
        }
    }
    Ok(windows)
}

/// Reads `element` into an `AlertNode`, keeping the first "Allow" button it meets in `allow`, so a
/// press acts on the very button the classification read. Text and buttons are leaves: their
/// children are not read.
fn read_node(
    element: &AXElement,
    depth: usize,
    deadline: Deadline,
    allow: &mut Option<AXElement>,
) -> Result<AlertNode, AdapterError> {
    let role = surface_read::string(element, "AXRole", deadline)?.unwrap_or_default();
    let label = match role.as_str() {
        "AXStaticText" => surface_read::string(element, "AXValue", deadline)?,
        "AXButton" => surface_read::string(element, "AXTitle", deadline)?,
        _ => None,
    }
    .unwrap_or_default();
    if role == "AXButton" && label == "Allow" && allow.is_none() {
        *allow = Some(element.clone());
    }
    let mut children = Vec::new();
    if depth < MAX_DEPTH && role != "AXStaticText" && role != "AXButton" {
        for child in surface_read::elements(element, "AXChildren", deadline)? {
            children.push(read_node(&child, depth + 1, deadline, allow)?);
        }
    }
    Ok(AlertNode {
        role,
        label,
        children,
    })
}

/// Every window the drawing processes show right now, with its text.
pub(crate) fn open_alerts() -> Result<Vec<OpenAlert>, AdapterError> {
    let deadline = Deadline::after(READ_TIMEOUT_MS)?;
    let mut alerts = Vec::new();
    for (pid, index, window) in drawing_windows(deadline)? {
        let node = read_node(&window, 0, deadline, &mut None)?;
        alerts.push(OpenAlert { pid, index, node });
    }
    Ok(alerts)
}

fn sign_in_still_open(pid: i32, index: usize) -> Result<bool, AdapterError> {
    Ok(open_alerts()?.iter().any(|alert| {
        alert.pid == pid
            && alert.index == index
            && classify(&alert.node) == Some(AppleAlert::SignInRequest)
    }))
}

/// Why `press_allow` did or did not press.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PressOutcome {
    /// Allow was pressed and a read afterwards no longer finds the sign-in request.
    Confirmed,
    /// AXPress was sent, but the sign-in request still reads as open (or AXPress did not answer
    /// in time); the caller reads again before retrying.
    Unconfirmed(i32),
    /// The window is gone, or it is not Apple's own sign-in request: nothing was pressed.
    NotAppleSignIn,
    /// AXPress refused with this AX error code: nothing was pressed.
    Refused(i32),
}

const AX_ERROR_CANNOT_COMPLETE: i32 = -25204;

/// Presses Allow on window `index` of `pid`, only after reading that window again and finding
/// Apple's sign-in request there.
pub(crate) fn press_allow(pid: i32, index: usize) -> Result<PressOutcome, AdapterError> {
    let deadline = Deadline::after(READ_TIMEOUT_MS)?;
    let Some((_, _, window)) = drawing_windows(deadline)?
        .into_iter()
        .find(|(p, i, _)| *p == pid && *i == index)
    else {
        return Ok(PressOutcome::NotAppleSignIn);
    };
    let mut allow = None;
    let node = read_node(&window, 0, deadline, &mut allow)?;
    let (Some(AppleAlert::SignInRequest), Some(button)) = (classify(&node), allow) else {
        return Ok(PressOutcome::NotAppleSignIn);
    };
    let action = CFString::new("AXPress");
    let error = crate::tree::properties::ax_ipc::perform_action(
        &button,
        action.as_concrete_TypeRef(),
        deadline,
    )?;
    if error != 0 && error != AX_ERROR_CANNOT_COMPLETE {
        return Ok(PressOutcome::Refused(error));
    }
    Ok(if sign_in_still_open(pid, index)? {
        PressOutcome::Unconfirmed(error)
    } else {
        PressOutcome::Confirmed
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
                PressOutcome::Confirmed => {
                    println!("pressed");
                    0
                }
                PressOutcome::Unconfirmed(error) => {
                    println!("press sent (AX {error}) but the sign-in request still reads as open; read again before retrying");
                    3
                }
                PressOutcome::NotAppleSignIn => {
                    println!("not pressed: that alert is gone or is not Apple's sign-in request");
                    1
                }
                PressOutcome::Refused(error) => {
                    println!("not pressed: AXPress refused with AX error {error}");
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
