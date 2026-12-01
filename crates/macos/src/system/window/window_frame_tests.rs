use super::*;

fn sample_window() -> WindowInfo {
    WindowInfo {
        id: "w-1".into(),
        title: "Editor".into(),
        app: "FixtureApp".into(),
        pid: agent_desktop_core::ProcessId::new(42),
        process_instance: Some("inst-1".into()),
        bounds: None,
        state: Default::default(),
    }
}

fn rect(width: f64, height: f64) -> Rect {
    Rect {
        x: 10.0,
        y: 20.0,
        width,
        height,
    }
}

#[test]
fn clamped_restore_keeps_the_saved_frame_and_reports_size_held() {
    let mut forgot = false;
    let held = rect(900.0, 600.0);
    let report = finish_frame_restore(&sample_window(), rect(1200.0, 800.0), Some(held), || {
        forgot = true;
        Ok(())
    })
    .expect("clamped restore report");

    assert!(!forgot);
    assert_eq!(
        report.result.disposition(),
        DeliverySemantics::delivered_unverified()
    );
    let details = report.result.details.expect("clamped details");
    assert_eq!(details["size_held"], true);
    assert_eq!(details["observed_size"]["width"], 900.0);
    assert_eq!(details["observed_size"]["height"], 600.0);
}

#[test]
fn reached_restore_forgets_the_saved_frame_and_reports_verified_delivery() {
    let mut forgot = false;
    let report = finish_frame_restore(&sample_window(), rect(1200.0, 800.0), None, || {
        forgot = true;
        Ok(())
    })
    .expect("verified restore report");

    assert!(forgot);
    assert_eq!(
        report.result.disposition(),
        DeliverySemantics::delivered_verified()
    );
}
