use super::*;

#[test]
fn outside_a_scope_nothing_is_served() {
    assert_eq!(scoped_image_name(ProcessId::from(std::process::id())), None);
}

#[test]
fn the_scope_closes_when_the_body_returns_and_a_nested_scope_joins_it() {
    within_listing(|| {
        within_listing(|| {});
        SCOPE.with(|scope| assert!(matches!(*scope.borrow(), Scope::Open(_))));
    });
    SCOPE.with(|scope| assert!(matches!(*scope.borrow(), Scope::Inactive)));
}

#[test]
fn the_scope_closes_when_the_body_panics() {
    let caught = std::panic::catch_unwind(|| within_listing(|| panic!("body failed")));
    assert!(caught.is_err());
    SCOPE.with(|scope| assert!(matches!(*scope.borrow(), Scope::Inactive)));
}

#[cfg(target_os = "windows")]
#[test]
fn the_scope_serves_the_current_process_name_from_one_table() {
    let live = crate::system::process_table::live_image_name(ProcessId::from(std::process::id()));
    let scoped = within_listing(|| scoped_image_name(ProcessId::from(std::process::id())));
    assert_eq!(scoped, live);
    assert!(scoped.is_some());
}
