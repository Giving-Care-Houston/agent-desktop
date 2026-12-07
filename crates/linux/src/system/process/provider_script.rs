use agent_desktop_core::{
    AdapterError, Deadline, ErrorCode, ProviderScriptOutput, ProviderScriptRequest,
};

use super::bounded_command::{self, BoundedCommand, OUTPUT_LIMIT_KIND};

const INHERITED_ENV: [&str; 3] = ["PATH", "HOME", "TMPDIR"];
const HOST_DISPLAY_ENV: [(&str, &str); 4] = [
    ("WAYLAND_DISPLAY", "AD_HOST_WAYLAND_DISPLAY"),
    ("XDG_RUNTIME_DIR", "AD_HOST_XDG_RUNTIME_DIR"),
    ("DISPLAY", "AD_HOST_DISPLAY"),
    ("XAUTHORITY", "AD_HOST_XAUTHORITY"),
];
const TIMEOUT_MESSAGE: &str = "The provider script did not finish in time.";
const TIMEOUT_SUGGESTION: &str = "Run `agent-desktop sandbox status` to check the sandbox.";

pub(crate) fn run_provider_script(
    request: &ProviderScriptRequest,
) -> Result<ProviderScriptOutput, AdapterError> {
    let deadline = Deadline::from_duration(request.timeout)
        .map_err(|_| AdapterError::timeout(TIMEOUT_MESSAGE).with_suggestion(TIMEOUT_SUGGESTION))?;
    let mut env: Vec<_> = INHERITED_ENV
        .iter()
        .filter_map(|key| Some(((*key).into(), std::env::var_os(key)?)))
        .collect();
    env.extend(request.env.iter().map(|(k, v)| (k.into(), v.into())));
    env.extend(
        host_display_for(request, |key| std::env::var(key).ok())
            .into_iter()
            .map(|(k, v)| (k.into(), v.into())),
    );
    let mut args = vec![request.script.to_string_lossy().into_owned()];
    args.extend(request.args.iter().cloned());
    let policy = if forwards_stdin(&request.args) {
        bounded_command::RunPolicy::piped().forwarding_stdin()
    } else {
        bounded_command::RunPolicy::piped()
    };
    let command = BoundedCommand {
        program: "/bin/sh".into(),
        args,
        env,
        working_dir: request.working_dir.clone(),
        deadline,
        stdin: None,
        policy,
    };
    let output =
        bounded_command::run(&command).map_err(|error| map_runner_error(error, request))?;
    Ok(ProviderScriptOutput {
        status: output.status,
        stdout: output.stdout,
        stderr_tail: String::from_utf8_lossy(&output.stderr_tail).into_owned(),
    })
}

fn forwards_stdin(args: &[String]) -> bool {
    args.first().map(String::as_str) == Some("exec")
        && unsafe { libc::isatty(libc::STDIN_FILENO) } == 0
}

/// The caller's display endpoint under `AD_HOST_*` names, for `start` with the
/// window setting on and for no other verb. A nested compositor needs it to
/// draw its window; the provider keeps it out of the guest environment.
fn host_display_for(
    request: &ProviderScriptRequest,
    read: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let starts_window = request.args.first().is_some_and(|verb| verb == "start")
        && request
            .env
            .iter()
            .any(|(key, value)| key == "AD_SET_WINDOW" && value == "on");
    if !starts_window {
        return Vec::new();
    }
    HOST_DISPLAY_ENV
        .iter()
        .filter_map(|(host, forwarded)| Some(((*forwarded).to_owned(), read(host)?)))
        .collect()
}

fn map_runner_error(mut error: AdapterError, request: &ProviderScriptRequest) -> AdapterError {
    if error.code == ErrorCode::Timeout {
        return AdapterError::timeout(TIMEOUT_MESSAGE).with_suggestion(TIMEOUT_SUGGESTION);
    }
    let limit_kind = error
        .details
        .as_ref()
        .and_then(|details| details.get("kind"))
        .and_then(serde_json::Value::as_str);
    if limit_kind == Some(OUTPUT_LIMIT_KIND) {
        return AdapterError::new(
            ErrorCode::ActionFailed,
            "The provider script printed more output than agent-desktop reads.",
        )
        .with_suggestion(format!(
            "Check the log files in the working directory {}.",
            request.working_dir.display()
        ));
    }
    let detail = error.platform_detail.take().unwrap_or(error.message);
    error.message = "The provider script could not be run.".to_owned();
    error
        .with_suggestion(format!(
            "Check that the script at {} is readable and that {} is accessible.",
            request.script.display(),
            request.working_dir.display()
        ))
        .with_platform_detail(detail)
}

#[cfg(test)]
#[path = "provider_script_tests.rs"]
mod tests;
