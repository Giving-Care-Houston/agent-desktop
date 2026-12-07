use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agent_desktop_core::{Deadline, ErrorCode};

use super::eis::Emit;
use super::eis_session::EisSession;
use super::eis_transport::EisWire;
use super::eis_wire::BusPortal;
use super::eis_wire::restore_stored;
use crate::system::permissions::grant_request::save_issued;
use crate::system::permissions::grant_token::token_dir;

struct GrantedRequest {
    session: EisSession,
    token_saved: bool,
}

fn request_remote_desktop(
    deadline: Deadline,
) -> Result<GrantedRequest, agent_desktop_core::AdapterError> {
    let wire = EisWire::new(BusPortal::connect(deadline)?);
    let (session, token) =
        EisSession::request(wire, deadline.reserving(Duration::from_secs(2)), deadline)?;
    let token_saved = save_issued(token_dir().as_deref(), token.as_deref());
    Ok(GrantedRequest {
        session,
        token_saved,
    })
}

const KEY: u32 = 30;
const WEV_KEY: &str = "key: 38";
const WEV_LOG: &str = "/tmp/wev.log";
const DRIVER_INPUT: &str = "/tmp/kd.in";

fn deadline(ms: u64) -> Deadline {
    Deadline::detached_after(ms).expect("a deadline")
}

fn wev_lines() -> usize {
    std::fs::read_to_string(WEV_LOG).map_or(0, |text| text.lines().count())
}

fn wev_since(mark: usize) -> Vec<String> {
    std::fs::read_to_string(WEV_LOG)
        .unwrap_or_default()
        .lines()
        .skip(mark)
        .filter(|line| line.contains(WEV_KEY))
        .map(|line| line.split(']').next_back().unwrap_or("").trim().to_owned())
        .collect()
}

fn answer_dialog_until(done: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        while !done.load(Ordering::SeqCst) {
            std::fs::write(DRIVER_INPUT, "key 28 1\nkey 28 0\n").expect("an answer");
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(DRIVER_INPUT, "").expect("an end of the answer");
            std::thread::sleep(Duration::from_millis(1_500));
        }
    });
}

fn press_and_release(session: &mut super::eis_session::EisSession) {
    let down = Emit::Key {
        code: KEY,
        down: true,
    };
    let up = Emit::Key {
        code: KEY,
        down: false,
    };
    session.send(down, deadline(5_000)).expect("press");
    session.send(up, deadline(5_000)).expect("release");
}

fn delete_grant(token: &str) {
    let status = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "-d",
            "org.freedesktop.impl.portal.PermissionStore",
            "-o",
            "/org/freedesktop/impl/portal/PermissionStore",
            "-m",
            "org.freedesktop.impl.portal.PermissionStore.Delete",
            "remote-desktop",
            token,
        ])
        .status()
        .expect("gdbus");
    assert!(status.success());
}

fn stored_token() -> String {
    let dir = crate::system::permissions::grant_token::token_dir().expect("a runtime directory");
    crate::system::permissions::grant_token::read_in(&dir).expect("a stored token")
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_1_without_a_grant_refuses_before_the_portal() {
    let started = std::time::Instant::now();
    let error = restore_stored(deadline(5_000)).err().expect("a refusal");
    assert_eq!(error.code, ErrorCode::PermDenied);
    assert!(error.suggestion.unwrap().contains("permissions --request"));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_2_consent_then_delivery_over_eis() {
    let mark = wev_lines();
    let done = Arc::new(AtomicBool::new(false));
    answer_dialog_until(done.clone());
    let granted = request_remote_desktop(deadline(30_000));
    done.store(true, Ordering::SeqCst);
    let mut granted = granted.expect("a grant");
    assert!(granted.token_saved);
    press_and_release(&mut granted.session);
    std::thread::sleep(Duration::from_millis(1_500));
    let seen = wev_since(mark);
    assert!(seen.iter().any(|line| line.contains("pressed")), "{seen:?}");
    assert!(
        seen.iter().any(|line| line.contains("released")),
        "{seen:?}"
    );
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_3_a_second_process_restores_without_a_dialog() {
    let mark = wev_lines();
    let started = std::time::Instant::now();
    let mut session = restore_stored(deadline(10_000)).expect("a restore");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    press_and_release(&mut session);
    std::thread::sleep(Duration::from_millis(1_500));
    let seen = wev_since(mark);
    assert!(
        seen.iter().any(|line| line.contains("released")),
        "{seen:?}"
    );
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_4_a_held_key_is_released_when_the_session_closes() {
    let mark = wev_lines();
    let mut session = restore_stored(deadline(10_000)).expect("a restore");
    session
        .send(
            Emit::Key {
                code: KEY,
                down: true,
            },
            deadline(5_000),
        )
        .expect("press");
    std::thread::sleep(Duration::from_millis(300));
    session.close().expect("a close");
    std::thread::sleep(Duration::from_millis(1_500));
    let seen = wev_since(mark);
    assert!(
        seen.iter().any(|line| line.contains("released")),
        "{seen:?}"
    );
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_5_a_revoked_grant_refuses_before_start_and_shows_no_dialog() {
    let token = stored_token();
    delete_grant(&token);
    let mark = wev_lines();
    let error = restore_stored(deadline(10_000)).err().expect("a refusal");
    assert_eq!(error.code, ErrorCode::PermDenied);
    assert!(error.details.unwrap()["portal_started"] == false);
    assert!(wev_since(mark).is_empty());
}

#[test]
#[ignore = "needs a desktop session with a RemoteDesktop portal"]
fn live_6_an_unanswered_consent_closes_the_request_unconfirmed() {
    let error = request_remote_desktop(deadline(6_000))
        .err()
        .expect("a timeout");
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.details.unwrap()["cancellation"], "unconfirmed");
}
