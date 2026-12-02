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
    let error = activate("Missing.Package_0000000000000!App").expect_err("not installed");
    let detail = error.platform_detail.clone().unwrap_or_default();
    println!("activation refusal: {:?} {detail}", error.code);
    if detail.contains("80270254") || detail.contains("80270250") {
        assert_eq!(error.code, ErrorCode::AppNotFound, "{error:?}");
    }
}
