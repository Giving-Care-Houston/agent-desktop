use super::*;

const USER: u32 = 501;
const OTHER_USER: u32 = 502;
const STAFF: u32 = 20;

#[test]
fn every_owner_group_and_mode_matches_the_trust_rule() {
    let mut trusted = 0_u32;
    for owner in [0, USER, OTHER_USER] {
        for group in [0, STAFF, ADMIN_GROUP] {
            for mode in 0..=0o7777_u32 {
                let verdict = is_trusted_directory(owner, group, mode, USER);
                let sticky = mode & 0o1000 != 0;
                let world = mode & 0o002 != 0;
                let group_write = mode & 0o020 != 0;
                if owner == OTHER_USER {
                    assert!(
                        !verdict,
                        "another user's directory is never trusted: {mode:o}"
                    );
                }
                if world && !sticky {
                    assert!(
                        !verdict,
                        "world-writable without sticky is never trusted: {mode:o}"
                    );
                }
                if group_write && !sticky && group != ADMIN_GROUP {
                    assert!(!verdict, "group {group} write is not trusted: {mode:o}");
                }
                let untrusted_world = world && !sticky;
                let untrusted_group = group_write && !sticky && group != ADMIN_GROUP;
                if owner != OTHER_USER && !untrusted_world && !untrusted_group {
                    assert!(
                        verdict,
                        "owner {owner} group {group} mode {mode:o} must be trusted"
                    );
                }
                trusted += u32::from(verdict);
            }
        }
    }
    assert!(trusted > 0);
}

#[test]
fn a_homebrew_cellar_is_trusted_and_a_staff_group_directory_is_not() {
    assert!(is_trusted_directory(USER, ADMIN_GROUP, 0o40775, USER));
    assert!(!is_trusted_directory(USER, STAFF, 0o40775, USER));
    assert!(!is_trusted_directory(USER, ADMIN_GROUP, 0o40777, USER));
    assert!(is_trusted_directory(0, 0, 0o41777, USER));
}
