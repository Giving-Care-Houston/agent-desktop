use super::WindowIds;

fn store(_name: &str) -> (WindowIds, std::path::PathBuf) {
    let dir = crate::system::test_support::scratch_dir::ScratchDir::new("ad-ids").into_path();
    let _ = std::fs::remove_dir_all(&dir);
    (WindowIds::at(dir.clone()), dir)
}

#[test]
fn a_remembered_id_comes_back_for_the_same_client_and_instance_only() {
    let (ids, dir) = store("round");
    ids.remember(0x40_0003, "0123456789abcdef0123456789abcdef:1", "w-1.3-a");
    assert_eq!(
        ids.recall(0x40_0003, "0123456789abcdef0123456789abcdef:1")
            .as_deref(),
        Some("w-1.3-a")
    );
    assert_eq!(
        ids.recall(0x40_0003, "0123456789abcdef0123456789abcdef:2"),
        None
    );
    assert_eq!(
        ids.recall(0x40_0004, "0123456789abcdef0123456789abcdef:1"),
        None
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_id_for_a_reused_client_replaces_the_old_one() {
    let (ids, dir) = store("replace");
    ids.remember(7, "0123456789abcdef0123456789abcdef:1", "w-1.3-a");
    ids.remember(7, "0123456789abcdef0123456789abcdef:1", "w-1.3-b");
    assert_eq!(
        ids.recall(7, "0123456789abcdef0123456789abcdef:1")
            .as_deref(),
        Some("w-1.3-b")
    );
    let _ = std::fs::remove_dir_all(dir);
}
