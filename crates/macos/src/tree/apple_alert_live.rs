//! Live half of `apple_alert`: finds the drawing processes, reads their windows into `AlertNode`
//! trees and presses Allow on Apple's own sign-in request. Mirrors apple_dialog_ax.py's `_windows`,
//! `_text` and `press`.

use std::ffi::c_void;

use agent_desktop_core::{AdapterError, Deadline};
use core_foundation::base::{CFEqual, CFType, CFTypeRef, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};

use super::{AlertDesk, AlertNode, AppleAlert, MAX_DEPTH, PressOutcome, classify, press_sign_in};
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

/// Every `AXWindow` child of `pid`, in order. The application's `AXWindows` list leaves these
/// windows out, so they are read from `AXChildren`.
fn pid_windows(pid: i32, deadline: Deadline) -> Result<Vec<AXElement>, AdapterError> {
    let mut windows = Vec::new();
    for child in surface_read::elements(&element_for_pid(pid), "AXChildren", deadline)? {
        if surface_read::string(&child, "AXRole", deadline)?.as_deref() == Some("AXWindow") {
            windows.push(child);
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
    if role == "AXButton" && super::plain(&label) == "allow" && allow.is_none() {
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
    for name in DRAWING_PROCESSES {
        for pid in pids_named(name)? {
            for (i, window) in pid_windows(pid, deadline)?.iter().enumerate() {
                let node = read_node(window, 0, deadline, &mut None)?;
                alerts.push(OpenAlert {
                    pid,
                    index: i + 1,
                    node,
                });
            }
        }
    }
    Ok(alerts)
}

/// A live window plus the Allow button read inside it. Two are equal when they are the same
/// Accessibility element (CFEqual), not merely the same text.
pub(crate) struct LiveWindow {
    window: AXElement,
    allow: Option<AXElement>,
}

impl PartialEq for LiveWindow {
    fn eq(&self, other: &Self) -> bool {
        unsafe { CFEqual(self.window.0 as CFTypeRef, other.window.0 as CFTypeRef) != 0 }
    }
}

/// Apple's own platform binaries for the two alert programs (TN3127 code-signing requirement
/// language; the identifiers are what `codesign -dv` shows on macOS 27).
const APPLE_ALERT_REQUIREMENT: &str = "anchor apple and (identifier \"com.apple.UserNotificationCenter\" \
     or identifier \"com.apple.authkit.AuthKitHeadlessUIHelper\")";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributePid: CFStringRef;
    fn SecCodeCopyGuestWithAttributes(
        host: *const c_void,
        attributes: CFDictionaryRef,
        flags: u32,
        guest: *mut CFTypeRef,
    ) -> i32;
    fn SecRequirementCreateWithString(
        text: CFStringRef,
        flags: u32,
        requirement: *mut CFTypeRef,
    ) -> i32;
    fn SecCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> i32;
}

/// True when the running process `pid` passes `APPLE_ALERT_REQUIREMENT`: its signature is valid
/// and anchored at Apple itself. Any failure (no such process, not Apple's) is false.
pub(crate) fn signed_by_apple(pid: i32) -> bool {
    let attributes = CFDictionary::from_CFType_pairs(&[(
        unsafe { CFString::wrap_under_get_rule(kSecGuestAttributePid) }.as_CFType(),
        CFNumber::from(pid).as_CFType(),
    )]);
    let mut code: CFTypeRef = std::ptr::null();
    let mut requirement: CFTypeRef = std::ptr::null();
    let text = CFString::new(APPLE_ALERT_REQUIREMENT);
    unsafe {
        if SecCodeCopyGuestWithAttributes(
            std::ptr::null(),
            attributes.as_concrete_TypeRef(),
            0,
            &mut code,
        ) != 0
            || code.is_null()
        {
            return false;
        }
        let code = CFType::wrap_under_create_rule(code);
        if SecRequirementCreateWithString(text.as_concrete_TypeRef(), 0, &mut requirement) != 0
            || requirement.is_null()
        {
            return false;
        }
        let requirement = CFType::wrap_under_create_rule(requirement);
        SecCodeCheckValidity(code.as_CFTypeRef(), 0, requirement.as_CFTypeRef()) == 0
    }
}

/// The real screen, read through Accessibility.
struct LiveDesk;

impl AlertDesk for LiveDesk {
    type Window = LiveWindow;

    fn windows(&self, pid: i32) -> Result<Vec<(LiveWindow, AlertNode)>, AdapterError> {
        let deadline = Deadline::after(READ_TIMEOUT_MS)?;
        let mut windows = Vec::new();
        for window in pid_windows(pid, deadline)? {
            let mut allow = None;
            let node = read_node(&window, 0, deadline, &mut allow)?;
            windows.push((LiveWindow { window, allow }, node));
        }
        Ok(windows)
    }

    fn drawn_by_apple(&self, pid: i32) -> Result<bool, AdapterError> {
        Ok(signed_by_apple(pid))
    }

    fn press_allow(&self, window: &LiveWindow) -> Result<i32, AdapterError> {
        let button = window
            .allow
            .as_ref()
            .ok_or_else(|| AdapterError::internal("the sign-in request has no Allow button"))?;
        let action = CFString::new("AXPress");
        crate::tree::properties::ax_ipc::perform_action(
            button,
            action.as_concrete_TypeRef(),
            Deadline::after(READ_TIMEOUT_MS)?,
        )
    }
}

const USAGE: &str = "usage: agent-desktop-apple-alert read | code | press PID N
  read          one \"@@window<TAB>pid<TAB>index\" line per window, then its text (same as apple_dialog_ax.py)
  code          the six digits of Apple's open verification-code alert; exit 1 when none is open
  press PID N   presses Allow on window N of PID, only if PID is Apple's own signed alert program and
                the window has Apple's exact sign-in request layout";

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
            (Ok(pid), Ok(index)) => press_sign_in(&LiveDesk, pid, index).map(|outcome| match outcome {
                PressOutcome::Confirmed => {
                    println!("pressed");
                    0
                }
                PressOutcome::Unconfirmed {
                    ax_error,
                    read_error: None,
                } => {
                    println!("press sent (AX {ax_error}) but the sign-in request still shows; read again before retrying");
                    3
                }
                PressOutcome::Unconfirmed {
                    ax_error,
                    read_error: Some(error),
                } => {
                    println!("press sent (AX {ax_error}) but the check afterwards failed ({error}); read again before retrying");
                    3
                }
                PressOutcome::NotAppleSignIn => {
                    println!("not pressed: that alert is gone, is not Apple's sign-in request, or its program is not Apple's own");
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
