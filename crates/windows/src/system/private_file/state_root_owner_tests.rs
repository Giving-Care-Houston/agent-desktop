use super::Scratch;
use crate::system::private_file::WindowsPrivateFile;
use crate::system::private_file::owner::forced_foreign_owner::with_forced_foreign_owner;
use agent_desktop_core::PrivateFileOps;
use std::io::ErrorKind;

#[test]
fn a_directory_this_process_created_is_owned_by_the_current_user() {
    let scratch = Scratch::new("owner-state-root");
    let meta = std::fs::metadata(scratch.path()).unwrap();

    let owned = WindowsPrivateFile::new()
        .directory_owned_by_current_user(scratch.path(), &meta)
        .unwrap();

    assert!(owned);
}

#[test]
fn a_directory_owned_by_a_foreign_principal_is_not_the_current_users() {
    let scratch = Scratch::new("owner-state-root-foreign");
    let meta = std::fs::metadata(scratch.path()).unwrap();

    let owned = with_forced_foreign_owner(|| {
        WindowsPrivateFile::new()
            .directory_owned_by_current_user(scratch.path(), &meta)
            .unwrap()
    });

    assert!(!owned);
}

#[test]
fn a_junction_in_place_of_the_state_root_is_an_error_not_an_answer() {
    let scratch = Scratch::new("owner-state-root-junction");
    let target = scratch.path().join("target");
    std::fs::create_dir_all(&target).unwrap();
    let link = scratch.path().join("link");
    crate::system::private_file::tests::create_junction(&link, &target);
    let meta = std::fs::metadata(&target).unwrap();

    let refused = WindowsPrivateFile::new()
        .directory_owned_by_current_user(&link, &meta)
        .unwrap_err();

    assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_file_in_place_of_the_state_root_is_an_error_not_an_answer() {
    let scratch = Scratch::new("owner-state-root-file");
    let file = scratch.path().join("file.txt");
    std::fs::write(&file, b"x").unwrap();
    let meta = std::fs::metadata(&file).unwrap();

    let result = WindowsPrivateFile::new().directory_owned_by_current_user(&file, &meta);

    assert!(result.is_err());
}
