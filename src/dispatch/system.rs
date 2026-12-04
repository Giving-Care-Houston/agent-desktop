use agent_desktop_core::{
    AppError, PermissionReport, PlatformAdapter,
    commands::{
        permissions as permissions_command, skills as skills_command, wait as wait_command,
        wait_surface::SurfaceWait,
    },
    context::CommandContext,
};
use serde_json::Value;

use crate::cli_args::{
    skills::{SkillsAction, SkillsArgs},
    system::{PermissionsArgs, WaitArgs},
};

pub(super) fn wait(
    args: WaitArgs,
    adapter: &dyn PlatformAdapter,
    context: &CommandContext,
) -> Result<Value, AppError> {
    wait_command::execute(core_wait_args(&args)?, adapter, context)
}

const DEFAULT_WAIT_TIMEOUT_MS: u64 = 30_000;

pub(crate) fn core_wait_args(args: &WaitArgs) -> Result<wait_command::WaitArgs, AppError> {
    if args.mode.ms.is_some() && args.timeout.is_some() {
        return Err(AppError::invalid_input_with_suggestion(
            "--timeout is not valid with a duration wait, which ends after its duration",
            "Remove --timeout, or use another wait mode.",
        ));
    }
    Ok(wait_command::WaitArgs {
        mode: wait_command::WaitModeArgs {
            ms: args.mode.ms,
            element: args.mode.element.clone(),
            window: args.mode.window.clone(),
            text: args.mode.text.clone(),
            surface: SurfaceWait::from_flags(
                args.mode.menu,
                args.mode.menu_closed,
                args.mode.notification,
                args.event.surface.as_deref(),
            )?,
            event: args.event.event.clone(),
            window_id: args.event.window_id.clone(),
        },
        predicate: wait_command::WaitPredicateArgs {
            predicate: args.predicate.predicate.clone(),
            value: args.predicate.value.clone(),
            action: args.predicate.action.clone(),
            count: args.predicate.count,
        },
        timeout_ms: args.timeout.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
        app: args.app.clone(),
    })
}

pub(super) fn permissions(
    args: PermissionsArgs,
    adapter: &dyn PlatformAdapter,
    permission_report: &PermissionReport,
) -> Result<Value, AppError> {
    permissions_command::execute_with_report(
        permissions_command::PermissionsArgs {
            request: args.request,
            guide: args.guide,
        },
        adapter,
        permission_report,
    )
}

pub(super) fn skills(args: SkillsArgs) -> Result<Value, AppError> {
    match args.action.unwrap_or(SkillsAction::List) {
        SkillsAction::List => skills_command::list(),
        SkillsAction::Path => skills_command::path(),
        SkillsAction::Get(get) => skills_command::get(skills_command::GetArgs {
            name: get.name,
            full: get.full,
            reference: get.reference,
        }),
    }
}
