use super::*;
use std::os::unix::fs::PermissionsExt;

const ADMIN_GROUP: u32 = 80;

fn fixture_root() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "clipboard-helper-stage-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    root
}

fn admin_group_prefix(root: &Path) -> PathBuf {
    let prefix = root.join("prefix");
    std::fs::create_dir(&prefix).unwrap();
    std::fs::set_permissions(&prefix, std::fs::Permissions::from_mode(0o775)).unwrap();
    std::os::unix::fs::chown(&prefix, None, Some(ADMIN_GROUP))
        .expect("this test needs the account to be in group admin (macOS dev accounts and GitHub macOS runners are)");
    prefix
}

fn signed_helper(prefix: &Path) -> PathBuf {
    let helper = prefix.join(protocol::HELPER_BASENAME);
    std::fs::copy("/usr/bin/true", &helper).unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    helper
}

#[test]
fn admin_group_ancestor_stages_and_executes_a_private_copy() {
    let root = fixture_root();
    let prefix = admin_group_prefix(&root);
    let helper = signed_helper(&prefix);
    let identity = HelperIdentity::read(helper.clone()).unwrap();
    assert!(identity.requires_staging());

    let prepared = PreparedHelper::from_identity(identity).unwrap();
    assert_ne!(prepared.path(), helper);
    let directory = prepared.path().parent().unwrap().to_path_buf();
    assert_ne!(directory, prefix);
    for path in [&directory, prepared.path()] {
        let metadata = std::fs::metadata(path).unwrap();
        assert_eq!(
            metadata.mode() & 0o077,
            0,
            "{} must stay private",
            path.display()
        );
        assert_eq!(metadata.uid(), unsafe { libc::geteuid() });
    }

    std::fs::write(&helper, b"#!/bin/sh\nexit 42\n").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    prepared.revalidate().unwrap();
    let status = std::process::Command::new(prepared.path())
        .status()
        .unwrap();
    assert!(
        status.success(),
        "staged signed helper exited with {status}"
    );

    let staged_path = prepared.path().to_path_buf();
    drop(prepared);
    assert!(!staged_path.exists());
    assert!(!directory.exists());

    std::fs::remove_file(helper).unwrap();
    std::fs::remove_dir(prefix).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn staged_bytes_come_from_the_open_descriptor_not_the_path() {
    let root = fixture_root();
    let prefix = admin_group_prefix(&root);
    let helper = prefix.join(protocol::HELPER_BASENAME);
    std::fs::write(&helper, b"ORIGINAL").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    let identity = HelperIdentity::read(helper.clone()).unwrap();
    assert!(identity.requires_staging());
    let mut opened = identity.open_verified().unwrap();

    let replacement = prefix.join("replacement");
    std::fs::write(&replacement, b"REPLACED").unwrap();
    std::fs::set_permissions(&replacement, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::rename(&replacement, &helper).unwrap();

    let directory = private_staging_dir().unwrap();
    let staged = stage_open_file(&mut opened, &directory).unwrap();
    assert_eq!(std::fs::read(&staged).unwrap(), b"ORIGINAL");
    assert_eq!(std::fs::metadata(&staged).unwrap().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(&directory).unwrap().mode() & 0o777, 0o700);

    std::fs::remove_file(staged).unwrap();
    std::fs::remove_dir(directory).unwrap();
    std::fs::remove_file(helper).unwrap();
    std::fs::remove_dir(prefix).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn group_writable_helper_file_is_rejected() {
    let root = fixture_root();
    let helper = root.join(protocol::HELPER_BASENAME);
    std::fs::write(&helper, b"helper").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o770)).unwrap();

    assert!(HelperIdentity::read(helper.clone()).is_err());

    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::remove_file(helper).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn a_symlinked_helper_is_rejected() {
    let root = fixture_root();
    let target = root.join("target");
    std::fs::write(&target, b"helper").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = root.join(protocol::HELPER_BASENAME);
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert!(HelperIdentity::read(link.clone()).is_err());

    std::fs::remove_file(link).unwrap();
    std::fs::remove_file(target).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn a_world_writable_non_sticky_ancestor_is_rejected() {
    let root = fixture_root();
    let prefix = root.join("prefix");
    std::fs::create_dir(&prefix).unwrap();
    std::fs::set_permissions(&prefix, std::fs::Permissions::from_mode(0o777)).unwrap();
    let helper = prefix.join(protocol::HELPER_BASENAME);
    std::fs::write(&helper, b"helper").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert!(HelperIdentity::read(helper.clone()).is_err());

    std::fs::remove_file(helper).unwrap();
    std::fs::remove_dir(prefix).unwrap();
    std::fs::remove_dir(root).unwrap();
}
