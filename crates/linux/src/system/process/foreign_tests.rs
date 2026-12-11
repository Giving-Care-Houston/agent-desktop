use super::*;

#[test]
fn a_recorded_pid_has_a_token_and_a_stranger_has_none() {
    record(4_000_001, instance_of("guid", ":1.5"));
    assert_eq!(token(4_000_001).as_deref(), Some("bus:guid::1.5"));
    assert_eq!(token(4_000_002), None);
}

#[test]
fn only_a_token_that_carries_the_prefix_is_adopted() {
    adopt(4_000_003, Some("boot:77"));
    assert_eq!(token(4_000_003), None);
    adopt(4_000_003, Some("bus:g::1.9"));
    assert_eq!(token(4_000_003).as_deref(), Some("bus:g::1.9"));
}

#[test]
fn adopted_token_is_not_overwritten() {
    adopt(4_000_004, Some("bus:g1::1.42"));
    record(4_000_004, instance_of("g2", ":1.99"));
    assert_eq!(token(4_000_004).as_deref(), Some("bus:g1::1.42"));
}

#[test]
fn unique_name_is_not_overwritten() {
    record(4_000_005, instance_of("g1", ":1.42"));
    record(4_000_005, instance_of("g1", "org.gnome.Shell"));
    assert_eq!(token(4_000_005).as_deref(), Some("bus:g1::1.42"));
    record(4_000_005, instance_of("g2", "org.gnome.Shell"));
    assert_eq!(token(4_000_005).as_deref(), Some("bus:g1::1.42"));
    record(4_000_005, instance_of("g3", ":1.99"));
    assert_eq!(token(4_000_005).as_deref(), Some("bus:g1::1.42"));
}

#[test]
fn same_bus_reused_pid_updates_recorded_token() {
    record(4_000_007, instance_of("g1", ":1.5"));
    record(4_000_007, instance_of("g1", ":1.9"));
    assert_eq!(token(4_000_007).as_deref(), Some("bus:g1::1.9"));
}

#[test]
fn same_bus_reused_pid_updates_adopted_token() {
    adopt(4_000_008, Some("bus:g1::1.5"));
    record(4_000_008, instance_of("g1", ":1.9"));
    assert_eq!(token(4_000_008).as_deref(), Some("bus:g1::1.9"));
}

#[test]
fn well_known_name_is_upgraded_to_unique_name() {
    record(4_000_006, instance_of("g2", "org.gnome.Shell"));
    record(4_000_006, instance_of("g1", ":1.42"));
    assert_eq!(token(4_000_006).as_deref(), Some("bus:g1::1.42"));
}

#[test]
fn own_pid_is_never_recorded_as_foreign() {
    let pid = std::process::id();
    record(pid, instance_of("g", ":1.42"));
    adopt(pid, Some("bus:g::1.42"));
    assert_eq!(token(pid), None);
}

#[cfg(target_os = "linux")]
#[test]
fn local_instance_can_read_stat_despite_foreign_pid_collision() {
    use crate::system::process::{identity::Identity, liveness, proc_stat, process_facts};
    use crate::system::signal::{self, Sent, Signal};

    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .expect("sleep spawns");
    let pid = child.id();
    let instance = process_facts::read(pid).expect("child is running").instance;
    record(pid, instance_of("g", ":1.42"));
    let local_identity = liveness::identity(pid, &instance);
    let local_liveness = liveness::liveness(pid, &instance);
    let foreign_identity = liveness::identity(pid, "bus:g::1.42");
    let guarded_stat = proc_stat::read_stat(pid);
    let foreign_signal = signal::send(pid, "bus:g::1.42", Signal::Term);
    let local_signal = signal::send(pid, &instance, Signal::Term);
    FOREIGN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
        .unwrap()
        .remove(&pid);
    let _ = child.kill();
    child.wait().expect("child can be reaped");

    assert_eq!(local_identity, Identity::Same);
    assert_eq!(local_liveness, liveness::Liveness::Alive);
    assert_eq!(foreign_identity, Identity::Unreadable);
    assert_eq!(guarded_stat, Err(()));
    assert!(foreign_signal.is_err());
    assert_eq!(
        local_signal.expect("local signal is delivered"),
        Sent::Delivered
    );
}
