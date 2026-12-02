//! Launching a packaged (Store or MSIX) application by its application user
//! model id, which has no executable path to start.

#[cfg(target_os = "windows")]
use core::ffi::c_void;

use agent_desktop_core::{
    AdapterError, Deadline, ErrorCode, InteractionLease, LaunchArrival, ProcessId,
    system::launch_options::LaunchOptions, system::launch_result::LaunchResult,
};

use super::super::process_identity::ProcessIdentity;
use super::launch_watch::{Target, observe_window};
use super::{after_launch, before_launch, spawned_result};

#[cfg(target_os = "windows")]
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR};

const APPS_FOLDER_PREFIX: &str = "shell:appsfolder\\";
const MAX_APP_ID_LENGTH: usize = 256;

/// The application user model id a launch target names, or `None` when the
/// target is a path or a bare program name.
///
/// Two shapes name a packaged application: the shell form
/// `shell:AppsFolder\<id>`, and the bare form
/// `<package family>!<application>` whose family is `<name>_<publisher id>`.
pub(super) fn packaged_app_id(target: &str) -> Option<String> {
    let lowered = target.to_ascii_lowercase();
    let id = if lowered.starts_with(APPS_FOLDER_PREFIX) {
        &target[APPS_FOLDER_PREFIX.len()..]
    } else {
        target
    };
    let shell_form = id.len() != target.len();
    let sound = !id.is_empty()
        && id.len() <= MAX_APP_ID_LENGTH
        && !id.contains("..")
        && !id.contains('/')
        && !id.chars().any(char::is_control);
    if !sound {
        return None;
    }
    (shell_form || has_application_id_shape(id)).then(|| id.to_string())
}

fn has_application_id_shape(id: &str) -> bool {
    let Some((family, application)) = id.split_once('!') else {
        return false;
    };
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    plain(family) && family.contains('_') && plain(application) && !application.contains('!')
}

pub(super) fn launch_packaged(
    id: &str,
    options: &LaunchOptions,
    deadline: Deadline,
    lease: InteractionLease,
) -> Result<LaunchResult, AdapterError> {
    deadline.ensure_remaining().map_err(before_launch)?;
    let arguments = activation_arguments(options).map_err(before_launch)?;
    if !options.attach_if_running {
        refuse_if_running(id, &running_pids(id)).map_err(before_launch)?;
    }
    let begun_ms = unix_now_ms();
    let pid = activate(id, arguments.as_deref()).map_err(before_launch)?;
    let identity = ProcessIdentity::capture(pid)
        .map_err(after_launch)?
        .ok_or_else(|| {
            after_launch(
                AdapterError::new(
                    ErrorCode::AppUnresponsive,
                    "Activated process has no exact process instance token",
                )
                .with_details(serde_json::json!({ "pid": pid, "complete": false })),
            )
        })?;
    let token = identity.token();
    let target = Target {
        pid,
        process_instance: &token,
        started_ms: identity.started_unix_ms(),
        resident: None,
    };
    let sighting = observe_window(&target, options, deadline)?;
    drop(lease);
    let mut result = spawned_result(id, pid, token, sighting);
    if identity.started_unix_ms() < begun_ms && result.window.is_some() {
        result.disposition = LaunchArrival::Forwarded.facts().disposition();
    }
    Ok(result)
}

/// The argument string a packaged activation carries, or `INVALID_ARGS` for
/// an option activation cannot honor: it has no environment and no working
/// directory to set, and dropping them silently would run a different launch.
fn activation_arguments(options: &LaunchOptions) -> Result<Option<String>, AdapterError> {
    if !options.env.is_empty() || options.cwd.is_some() {
        return Err(AdapterError::new(
            ErrorCode::InvalidArgs,
            "A packaged application launch takes no --env or --cwd",
        ));
    }
    if options.args.is_empty() {
        return Ok(None);
    }
    let quoted: Vec<String> = options
        .args
        .iter()
        .map(|arg| super::quote_arg(arg))
        .collect();
    Ok(Some(quoted.join(" ")))
}

fn refuse_if_running(id: &str, running: &[ProcessId]) -> Result<(), AdapterError> {
    if running.is_empty() {
        Ok(())
    } else {
        Err(agent_desktop_core::launch_already_running(id, running))
    }
}

#[cfg(target_os = "windows")]
fn running_pids(id: &str) -> Vec<ProcessId> {
    use windows_sys::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, CloseHandle};
    use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let _ = APPMODEL_ERROR_NO_PACKAGE;
    let Ok(rows) = super::super::process_table::process_snapshot() else {
        return Vec::new();
    };
    rows.into_iter()
        .filter(|row| {
            let handle =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, u32::from(row.pid)) };
            if handle.is_null() {
                return false;
            }
            let mut length = 0u32;
            unsafe { GetApplicationUserModelId(handle, &mut length, std::ptr::null_mut()) };
            let mut buffer = vec![0u16; length as usize];
            let status =
                unsafe { GetApplicationUserModelId(handle, &mut length, buffer.as_mut_ptr()) };
            unsafe { CloseHandle(handle) };
            status == 0
                && super::super::process_identity::wide_buffer_to_string(&buffer)
                    .eq_ignore_ascii_case(id)
        })
        .map(|row| row.pid)
        .collect()
}

#[cfg(not(target_os = "windows"))]
fn running_pids(_id: &str) -> Vec<ProcessId> {
    Vec::new()
}

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// The `IApplicationActivationManager` vtable slots this file calls, in
/// declaration order: the three `IUnknown` slots, then `ActivateApplication`.
#[cfg(target_os = "windows")]
#[repr(C)]
struct ActivationManagerVtable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    _add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate_application:
        unsafe extern "system" fn(*mut c_void, PCWSTR, PCWSTR, i32, *mut u32) -> HRESULT,
}

#[cfg(target_os = "windows")]
unsafe fn activation_vtable(instance: *mut c_void) -> *const ActivationManagerVtable {
    unsafe { *(instance as *const *const ActivationManagerVtable) }
}

/// Activates the packaged application and returns the pid it started.
///
/// The activation manager has no flag that starts a packaged application
/// without raising it, so this always takes the foreground. A launch that did
/// not ask to activate runs under the front guard, which puts the user's
/// window back.
#[cfg(target_os = "windows")]
fn activate(id: &str, arguments: Option<&str>) -> Result<ProcessId, AdapterError> {
    use windows::Win32::System::Com::{
        CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };

    const ACTIVATION_MANAGER_CLSID: GUID = GUID::from_u128(0x45ba127d_10a8_46ea_8ab7_56ea9078943c);
    const ACTIVATION_MANAGER_IID: GUID = GUID::from_u128(0x2e941141_7f97_4756_ba1d_9decde894a3d);
    const AO_NOERRORUI: i32 = 0x2;

    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    let argument_wide: Option<Vec<u16>> =
        arguments.map(|text| text.encode_utf16().chain(Some(0)).collect());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let creation: IUnknown =
            CoCreateInstance(&ACTIVATION_MANAGER_CLSID, None, CLSCTX_LOCAL_SERVER)
                .map_err(|error| activation_error(id, error.code().0))?;
        let mut manager: *mut c_void = std::ptr::null_mut();
        ((*activation_vtable(creation.as_raw())).query_interface)(
            creation.as_raw(),
            &ACTIVATION_MANAGER_IID,
            &mut manager,
        )
        .ok()
        .map_err(|error| activation_error(id, error.code().0))?;
        if manager.is_null() {
            const E_POINTER: i32 = 0x8000_4003_u32 as i32;
            return Err(activation_error(id, E_POINTER));
        }
        let mut pid = 0u32;
        let activated = ((*activation_vtable(manager)).activate_application)(
            manager,
            PCWSTR(wide.as_ptr()),
            argument_wide
                .as_ref()
                .map_or(PCWSTR::null(), |wide| PCWSTR(wide.as_ptr())),
            AO_NOERRORUI,
            &mut pid,
        );
        let _ = ((*activation_vtable(manager)).release)(manager);
        activated
            .ok()
            .map_err(|error| activation_error(id, error.code().0))?;
        Ok(ProcessId::from(pid))
    }
}

#[cfg(not(target_os = "windows"))]
fn activate(_id: &str, _arguments: Option<&str>) -> Result<ProcessId, AdapterError> {
    Err(AdapterError::not_supported("launch_app"))
}

#[cfg(target_os = "windows")]
fn activation_error(id: &str, hresult: i32) -> AdapterError {
    const E_APPLICATION_NOT_REGISTERED: i32 = 0x8027_0254_u32 as i32;
    const E_INVALID_APPLICATION_ID: i32 = 0x8027_0250_u32 as i32;
    let not_found = matches!(
        hresult,
        E_APPLICATION_NOT_REGISTERED | E_INVALID_APPLICATION_ID
    );
    let mut error = super::super::runtime::hresult::hresult_error(
        "ApplicationActivationManager",
        hresult,
        "activate the packaged application",
    );
    if not_found {
        error = AdapterError::new(
            ErrorCode::AppNotFound,
            "No installed packaged application has this application user model id",
        )
        .with_platform_detail(super::super::runtime::hresult::com_hresult_detail(hresult))
        .with_suggestion(
            "Pass an id from Get-StartApps (`<package family>!<application>`), optionally as `shell:AppsFolder\\<id>`.",
        );
    }
    error.with_details(serde_json::json!({ "app_name": id }))
}

#[cfg(test)]
#[path = "launch_packaged_tests.rs"]
mod tests;
