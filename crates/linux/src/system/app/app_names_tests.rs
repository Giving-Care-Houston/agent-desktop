use super::AppNames;

fn store(_name: &str) -> (AppNames, std::path::PathBuf) {
    let dir = crate::system::test_support::scratch_dir::ScratchDir::new("ad-names").into_path();
    let _ = std::fs::remove_dir_all(&dir);
    (AppNames { dir: dir.clone() }, dir)
}

#[test]
fn a_remembered_name_comes_back_for_the_same_bus_and_instance_only() {
    let (names, dir) = store("round");
    names.remember(":1.42", "0123456789abcdef0123456789abcdef:1", "QtApp");
    assert_eq!(
        names
            .recall(":1.42", "0123456789abcdef0123456789abcdef:1")
            .as_deref(),
        Some("QtApp")
    );
    assert_eq!(
        names.recall(":1.42", "0123456789abcdef0123456789abcdef:2"),
        None
    );
    assert_eq!(
        names.recall(":1.43", "0123456789abcdef0123456789abcdef:1"),
        None
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_name_for_a_reused_bus_name_replaces_the_old_one() {
    let (names, dir) = store("replace");
    names.remember(":1.42", "0123456789abcdef0123456789abcdef:1", "First");
    names.remember(":1.42", "0123456789abcdef0123456789abcdef:1", "Second");
    assert_eq!(
        names
            .recall(":1.42", "0123456789abcdef0123456789abcdef:1")
            .as_deref(),
        Some("Second")
    );
    let _ = std::fs::remove_dir_all(dir);
}
