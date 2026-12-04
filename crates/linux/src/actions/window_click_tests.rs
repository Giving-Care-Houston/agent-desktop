use super::same_bus;

#[test]
fn only_the_windows_own_bus_name_is_the_same_application() {
    assert!(same_bus(":1.42", ":1.42"));
    assert!(!same_bus(":1.43", ":1.42"));
    assert!(!same_bus("", ""));
}
