use super::*;

#[test]
fn the_shell_form_and_the_bare_form_name_a_packaged_application() {
    let id = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
    assert_eq!(packaged_app_id(id).as_deref(), Some(id));
    assert_eq!(
        packaged_app_id(&format!("shell:AppsFolder\\{id}")).as_deref(),
        Some(id)
    );
    assert_eq!(
        packaged_app_id(&format!("SHELL:APPSFOLDER\\{id}")).as_deref(),
        Some(id)
    );
}

#[test]
fn the_shell_form_accepts_a_classic_entry_the_bare_form_does_not() {
    let classic = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe";
    assert_eq!(
        packaged_app_id(&format!("shell:AppsFolder\\{classic}")).as_deref(),
        Some(classic)
    );
    assert_eq!(packaged_app_id(classic), None);
}

#[test]
fn paths_and_program_names_are_never_packaged_applications() {
    for target in [
        "notepad",
        "notepad.exe",
        "C:\\Windows\\notepad.exe",
        "\\\\host\\share\\app.exe",
        "app!x.exe",
        "name_family!",
        "!App",
        "name!App",
        "a_b!c!d",
        "a_b!c d",
        "",
    ] {
        assert_eq!(packaged_app_id(target), None, "{target:?}");
    }
}

#[test]
fn an_unsound_shell_form_is_refused() {
    for target in [
        "shell:AppsFolder\\",
        "shell:AppsFolder\\..\\x",
        "shell:AppsFolder\\a/b",
        "shell:AppsFolder\\a\u{0}b",
    ] {
        assert_eq!(packaged_app_id(target), None, "{target:?}");
    }
    let long = format!("shell:AppsFolder\\{}", "a".repeat(MAX_APP_ID_LENGTH + 1));
    assert_eq!(packaged_app_id(&long), None);
}

#[cfg(target_os = "windows")]
#[test]
fn an_unregistered_application_id_is_refused_and_a_registered_miss_is_app_not_found() {
    let error = activate("Missing.Package_0000000000000!App", None).expect_err("not installed");
    let detail = error.platform_detail.clone().unwrap_or_default();
    println!("activation refusal: {:?} {detail}", error.code);
    if detail.contains("80270254") || detail.contains("80270250") {
        assert_eq!(error.code, ErrorCode::AppNotFound, "{error:?}");
    }
}

fn options() -> LaunchOptions {
    LaunchOptions::default()
}

#[test]
fn a_running_packaged_app_refuses_a_launch_that_required_a_fresh_instance() {
    let error = refuse_if_running("Pkg_1234567890abc!App", &[ProcessId::new(7)])
        .expect_err("running instance refuses");
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(
        error.disposition,
        agent_desktop_core::DeliverySemantics::not_delivered()
    );
    assert!(refuse_if_running("Pkg_1234567890abc!App", &[]).is_ok());
}

#[test]
fn arguments_reach_the_activation_quoted_in_order() {
    let mut launch = options();
    launch.args = vec!["a b".to_string(), "c".to_string()];
    let text = activation_arguments(&launch).expect("args").expect("some");
    assert!(text.contains("a b"));
    assert!(text.ends_with(" c"));
    assert_eq!(activation_arguments(&options()).expect("none"), None);
}

#[test]
fn env_and_cwd_are_refused_instead_of_dropped() {
    let mut with_env = options();
    with_env.env.insert("K".to_string(), "V".to_string());
    let mut with_cwd = options();
    with_cwd.cwd = Some(std::path::PathBuf::from("C:\\work"));
    for launch in [with_env, with_cwd] {
        let error = activation_arguments(&launch).expect_err("refused");
        assert_eq!(error.code, ErrorCode::InvalidArgs);
    }
}
