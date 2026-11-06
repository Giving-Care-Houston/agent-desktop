use std::os::unix::fs::PermissionsExt;

use super::*;

#[test]
fn an_inherited_descriptor_must_be_a_nonnegative_integer() {
    assert_eq!(parse_fd("7").expect("a plain descriptor parses"), 7);
    for bad in ["-1", "x", ""] {
        let error = parse_fd(bad).expect_err("a malformed descriptor must be refused");
        assert_eq!(error.code, ErrorCode::InvalidArgs);
    }
}

#[test]
fn lock_root_selects_runtime_tmp_or_refuses() {
    let uid = unsafe { libc::geteuid() };
    let root =
        std::env::temp_dir().join(format!("agent-desktop-linux-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seats = root.join("seats");
    let run_user = root.join("run-user");
    let session = run_user.join(uid.to_string());
    std::fs::create_dir_all(&run_user).unwrap();

    assert_eq!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::SharedTmp
    );

    std::fs::create_dir(&seats).unwrap();
    assert_eq!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::MissingSession(session.clone())
    );

    std::fs::create_dir(&session).unwrap();
    std::fs::set_permissions(&session, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::InvalidRuntime(_)
    ));

    std::fs::set_permissions(&session, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::UserRuntime(session.clone())
    );

    std::fs::remove_dir(&seats).unwrap();
    assert_eq!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::UserRuntime(session.clone())
    );

    std::fs::remove_dir(&session).unwrap();
    std::os::unix::fs::symlink(&root, &session).unwrap();
    assert!(matches!(
        resolve_lock_root(&seats, &run_user, uid),
        LockRoot::InvalidRuntime(_)
    ));

    std::fs::remove_dir_all(&root).unwrap();
}
