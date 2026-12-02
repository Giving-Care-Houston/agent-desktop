use super::dispatch;
use crate::cli::Cli;
use agent_desktop_core::{
    ActionOps, AdapterError, AppError, Deadline, ErrorCode, InputOps, ObservationOps,
    PermissionReport, SystemOps, WindowFilter, WindowInfo, context::CommandContext,
};
use clap::Parser;

struct SessionAwareAdapter {
    explains: bool,
}

impl ObservationOps for SessionAwareAdapter {
    fn explain_failure(&self, error: AdapterError) -> AdapterError {
        if self.explains {
            return AdapterError::new(ErrorCode::ActionFailed, "The screen is locked")
                .with_details(serde_json::json!({"kind": "screen_locked"}))
                .with_platform_detail(error.message);
        }
        error
    }

    fn list_windows(
        &self,
        _filter: &WindowFilter,
        _deadline: Deadline,
    ) -> Result<Vec<WindowInfo>, AdapterError> {
        Err(AdapterError::new(
            ErrorCode::AppUnresponsive,
            "CoreGraphics returned no active displays",
        ))
    }
}

impl ActionOps for SessionAwareAdapter {}

impl InputOps for SessionAwareAdapter {}

impl SystemOps for SessionAwareAdapter {}

fn failed_list_windows(adapter: &SessionAwareAdapter) -> AdapterError {
    let command = Cli::try_parse_from(["agent-desktop", "list-windows"])
        .expect("command parses")
        .command
        .expect("subcommand is present");
    match dispatch(
        command,
        adapter,
        &PermissionReport::default(),
        &CommandContext::default(),
    ) {
        Err(AppError::Adapter(error)) => error,
        other => panic!("expected an adapter error, got {other:?}"),
    }
}

#[test]
fn a_failed_command_passes_through_the_platform_explanation_once_at_dispatch() {
    let error = failed_list_windows(&SessionAwareAdapter { explains: true });

    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.details.unwrap()["kind"], "screen_locked");
    assert_eq!(
        error.platform_detail.as_deref(),
        Some("CoreGraphics returned no active displays")
    );
}

#[test]
fn a_platform_with_nothing_to_explain_keeps_the_original_failure() {
    let error = failed_list_windows(&SessionAwareAdapter { explains: false });

    assert_eq!(error.code, ErrorCode::AppUnresponsive);
}
