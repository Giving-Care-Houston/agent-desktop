use super::*;
use crate::WindowFilter;
use crate::adapter::{ActionOps, InputOps, ObservationOps, SystemOps};
use crate::locator::live_locator::{ObservationRequest, ObservationRoot};

#[derive(Default)]
struct SurfaceAdapter {
    windows: Vec<WindowInfo>,
    surface_on: &'static str,
    apps: Vec<crate::AppInfo>,
    surface_window: Option<WindowInfo>,
    shell: Option<Result<WindowInfo, crate::AdapterError>>,
}

impl ObservationOps for SurfaceAdapter {
    fn list_windows(
        &self,
        filter: &WindowFilter,
        _deadline: crate::Deadline,
    ) -> Result<Vec<WindowInfo>, crate::AdapterError> {
        Ok(self
            .windows
            .iter()
            .filter(|window| !filter.focused_only || window.state.is_focused)
            .cloned()
            .collect())
    }

    fn query_app_inventory(
        &self,
        query: crate::AppInventoryQuery<'_>,
        _deadline: crate::Deadline,
    ) -> Result<crate::AppInventory, crate::AdapterError> {
        Ok(query.answer(self.apps.clone()))
    }

    fn focused_app(
        &self,
        _deadline: crate::Deadline,
    ) -> Result<Option<crate::AppInfo>, crate::AdapterError> {
        Ok(self.apps.first().cloned())
    }

    fn surface_window(
        &self,
        _app: &crate::AppInfo,
        _surface: crate::SnapshotSurface,
        _deadline: crate::Deadline,
    ) -> Result<Option<WindowInfo>, crate::AdapterError> {
        Ok(self.surface_window.clone())
    }

    fn resolve_shell_surface(
        &self,
        _surface: crate::SnapshotSurface,
        _deadline: crate::Deadline,
    ) -> Result<WindowInfo, crate::AdapterError> {
        self.shell
            .clone()
            .unwrap_or_else(|| Err(crate::AdapterError::not_supported("resolve_shell_surface")))
    }

    fn window_by_id(
        &self,
        id: &str,
        _deadline: crate::Deadline,
    ) -> Result<Option<WindowInfo>, crate::AdapterError> {
        Ok(self
            .windows
            .iter()
            .chain(self.surface_window.iter())
            .find(|window| window.id == id)
            .cloned())
    }

    fn observe_tree(
        &self,
        root: ObservationRoot<'_>,
        _request: &ObservationRequest,
    ) -> Result<crate::locator::live_locator::ObservedTree, crate::AdapterError> {
        let ObservationRoot::Window(window) = root else {
            panic!("a snapshot observes a window root");
        };
        if !window.state.accessible {
            return Err(crate::AdapterError::new(
                crate::ErrorCode::ActionNotSupported,
                "Window exists but is not exposed through accessibility",
            ));
        }
        if window.id != self.surface_on {
            return Err(crate::AdapterError::new(
                crate::ErrorCode::ElementNotFound,
                "No open alert in this window",
            ));
        }
        crate::adapter::observed_tree(
            &root,
            AccessibilityNode {
                ref_id: None,
                role: "sheet".into(),
                identity: Default::default(),
                presentation: Default::default(),
                children_count: None,
                subtree_truncated: false,
                children: Vec::new(),
            },
        )
    }
}

impl ActionOps for SurfaceAdapter {}
impl InputOps for SurfaceAdapter {}
impl SystemOps for SurfaceAdapter {
    fn supported_surfaces(&self) -> Vec<crate::SnapshotSurface> {
        vec![crate::SnapshotSurface::Sheet, crate::SnapshotSurface::Alert]
    }
}

fn app_window(id: &str, focused: bool) -> WindowInfo {
    WindowInfo {
        id: id.into(),
        state: crate::WindowState {
            is_focused: focused,
            visible: Some(true),
            ..Default::default()
        },
        title: "TextEdit".into(),
        app: "TextEdit".into(),
        pid: crate::ProcessId::new(10),
        process_instance: Some("instance-10".into()),
        bounds: None,
    }
}

fn alert_options() -> TreeOptions {
    TreeOptions {
        surface: crate::SnapshotSurface::Alert,
        ..Default::default()
    }
}

fn snapshot_alert(
    adapter: &SurfaceAdapter,
    app: Option<&str>,
    window_id: Option<&str>,
) -> Result<SnapshotResult, AppError> {
    build(
        adapter,
        &alert_options(),
        app,
        window_id,
        crate::Deadline::after(1_000).unwrap(),
    )
}

#[test]
fn an_unpinned_alert_is_found_on_whichever_window_holds_it() {
    let mut sheet_window = app_window("w-sheet", false);
    sheet_window.state.accessible = false;
    let adapter = SurfaceAdapter {
        windows: vec![
            sheet_window,
            app_window("w-1", true),
            app_window("w-2", false),
        ],
        surface_on: "w-2",
        ..Default::default()
    };

    let result = snapshot_alert(&adapter, Some("TextEdit"), None).unwrap();

    assert_eq!(result.owner.window().unwrap().id, "w-2");
}

#[test]
fn a_pinned_window_never_reads_another_windows_alert() {
    let adapter = SurfaceAdapter {
        windows: vec![app_window("w-1", true), app_window("w-2", false)],
        surface_on: "w-2",
        ..Default::default()
    };

    let error = snapshot_alert(&adapter, Some("TextEdit"), Some("w-1"))
        .err()
        .expect("the pinned window has no alert");

    assert_eq!(error.code(), "ELEMENT_NOT_FOUND");
}

#[test]
fn an_alert_without_app_is_found_on_another_window_of_the_frontmost_app() {
    let mut other_process = app_window("w-9", false);
    other_process.pid = crate::ProcessId::new(99);
    let adapter = SurfaceAdapter {
        windows: vec![
            app_window("w-1", true),
            other_process,
            app_window("w-2", false),
        ],
        surface_on: "w-2",
        ..Default::default()
    };

    let result = snapshot_alert(&adapter, None, None).unwrap();

    assert_eq!(result.owner.window().unwrap().id, "w-2");
}

#[test]
fn find_and_snapshot_reach_the_same_sheet() {
    use crate::commands::find::{FindArgs, FindFilterArgs, FindSelectionArgs};

    let adapter = SurfaceAdapter {
        windows: vec![app_window("w-main", true), app_window("w-sheet", false)],
        surface_on: "w-sheet",
        ..Default::default()
    };
    let options = TreeOptions {
        surface: crate::SnapshotSurface::Sheet,
        ..Default::default()
    };
    let snapshot = build(
        &adapter,
        &options,
        Some("TextEdit"),
        None,
        crate::Deadline::standard().unwrap(),
    )
    .expect("snapshot reaches the sheet window");
    let args = FindArgs {
        app: Some("TextEdit".into()),
        window_id: None,
        root: None,
        surface: crate::SnapshotSurface::Sheet,
        filter: FindFilterArgs {
            role: Some("sheet".into()),
            name: None,
            description: None,
            native_id: None,
            value: None,
            text: None,
            exact: true,
        },
        states: Vec::new(),
        selection: FindSelectionArgs {
            count: true,
            first: false,
            last: false,
            nth: None,
            limit: None,
        },
        timeout_ms: None,
    };
    let found = crate::commands::find::execute(args, &adapter, &CommandContext::default())
        .expect("find reaches the same sheet");

    assert_eq!(snapshot.owner.window().unwrap().id, "w-sheet");
    assert_eq!(found["count"], 1);
}

fn app(name: &str, pid: u32, instance: &str) -> crate::AppInfo {
    crate::AppInfo {
        aliases: Vec::new(),
        name: name.into(),
        pid: crate::ProcessId::new(pid),
        bundle_id: None,
        process_instance: Some(instance.into()),
        presentation: None,
    }
}

fn alert_window(id: &str) -> WindowInfo {
    let mut window = app_window(id, false);
    window.state.accessible = true;
    window
}

#[test]
fn an_alert_presented_in_an_unlisted_surface_window_is_reached() {
    let adapter = SurfaceAdapter {
        windows: Vec::new(),
        surface_on: "w-60",
        apps: vec![app("TextEdit", 10, "instance-10")],
        surface_window: Some(alert_window("w-60")),
        ..Default::default()
    };

    let result = snapshot_alert(&adapter, Some("TextEdit"), None).unwrap();

    assert_eq!(result.owner.window().unwrap().id, "w-60");
}

#[test]
fn an_alert_without_an_app_is_reached_through_the_focused_apps_surface_window() {
    let adapter = SurfaceAdapter {
        windows: Vec::new(),
        surface_on: "w-60",
        apps: vec![app("TextEdit", 10, "instance-10")],
        surface_window: Some(alert_window("w-60")),
        ..Default::default()
    };

    let result = snapshot_alert(&adapter, None, None).unwrap();

    assert_eq!(result.owner.window().unwrap().id, "w-60");
}

#[test]
fn the_surface_window_is_observed_before_a_normal_window() {
    let adapter = SurfaceAdapter {
        windows: vec![app_window("w-10", true)],
        surface_on: "w-99",
        apps: vec![app("TextEdit", 10, "instance-10")],
        surface_window: Some(alert_window("w-99")),
        ..Default::default()
    };

    let result = snapshot_alert(&adapter, Some("TextEdit"), None).unwrap();

    assert_eq!(result.owner.window().unwrap().id, "w-99");
}

#[test]
fn a_named_surface_window_is_checked_against_the_named_app() {
    let adapter = SurfaceAdapter {
        windows: Vec::new(),
        surface_on: "w-60",
        apps: vec![
            app("TextEdit", 10, "instance-10"),
            app("Other", 20, "instance-20"),
        ],
        surface_window: Some(alert_window("w-60")),
        ..Default::default()
    };
    let result = snapshot_alert(&adapter, Some("TextEdit"), Some("w-60")).unwrap();
    let error = snapshot_alert(&adapter, Some("Other"), Some("w-60"))
        .err()
        .expect("the named app does not own the surface window");

    assert_eq!(result.owner.window().unwrap().id, "w-60");
    assert_eq!(error.code(), "WINDOW_NOT_FOUND");
}

fn notification_center(
    adapter: &SurfaceAdapter,
    window_id: Option<&str>,
) -> Result<WindowInfo, AppError> {
    crate::snapshot::resolve_window_for_surface(
        adapter,
        None,
        window_id,
        crate::SnapshotSurface::NotificationCenter,
        crate::Deadline::after(1_000).unwrap(),
    )
}

#[test]
fn notification_center_is_routed_to_the_shell_seam() {
    let adapter = SurfaceAdapter {
        shell: Some(Ok(app_window("w-shell", false))),
        ..Default::default()
    };

    assert_eq!(notification_center(&adapter, None).unwrap().id, "w-shell");
}

#[test]
fn an_open_notification_center_rejects_another_window_id() {
    let adapter = SurfaceAdapter {
        windows: vec![app_window("w-other", false)],
        shell: Some(Ok(app_window("w-12", false))),
        ..Default::default()
    };

    let error = notification_center(&adapter, Some("w-other")).unwrap_err();

    assert_eq!(error.code(), "WINDOW_NOT_FOUND");
}

#[test]
fn a_closed_notification_center_never_falls_through_to_another_window() {
    let adapter = SurfaceAdapter {
        windows: vec![app_window("w-other", false)],
        shell: Some(Err(crate::AdapterError::new(
            crate::ErrorCode::WindowNotFound,
            "Notification Center is closed",
        ))),
        ..Default::default()
    };

    let error = notification_center(&adapter, Some("w-other")).unwrap_err();

    assert_eq!(error.code(), "WINDOW_NOT_FOUND");
    assert!(error.to_string().contains("closed"));
}
