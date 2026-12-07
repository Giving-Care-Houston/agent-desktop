use super::*;
use crate::system::display::session_services::{Facts, ServiceFact};

#[test]
fn the_request_runs_only_where_no_compositor_service_carries_input() {
    let all = |fact| Facts::filled(fact);
    assert!(request_carries_input(&Facts {
        portal_grant: ServiceFact::Unread,
        ..all(ServiceFact::Absent)
    }));
    for service in 0..3 {
        let mut facts = all(ServiceFact::Absent);
        match service {
            0 => facts.remote_desktop = ServiceFact::Present,
            1 => facts.virtual_keyboard = ServiceFact::Present,
            _ => facts.virtual_pointer = ServiceFact::Present,
        }
        assert!(!request_carries_input(&facts), "{service}");
    }
    assert!(!request_carries_input(&all(ServiceFact::Unread)));
}

#[test]
fn an_issued_token_is_stored_once_and_a_missing_one_stores_nothing() {
    let dir = std::env::temp_dir().join(format!("ad-request-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(save_issued(Some(&dir), Some("tok_1")));
    assert_eq!(read_in(&dir).as_deref(), Some("tok_1"));
    assert!(save_issued(Some(&dir), Some("tok_1")));
    assert!(!save_issued(Some(&dir), None));
    assert!(!save_issued(None, Some("tok_1")));
    let _ = std::fs::remove_dir_all(&dir);
}
