const ADMIN_GROUP: u32 = 80;
const STICKY: u32 = 0o1000;
const GROUP_WRITE: u32 = 0o020;
const WORLD_WRITE: u32 = 0o002;

/// A directory on a helper path is trusted when only root, the calling user or
/// the macOS `admin` group, whose members can already become root, can change
/// what it contains. A sticky directory keeps other users from replacing
/// entries they do not own. World write without the sticky bit is never trusted.
pub(crate) fn is_trusted_directory(owner: u32, group: u32, mode: u32, euid: u32) -> bool {
    let sticky = mode & STICKY != 0;
    (owner == 0 || owner == euid)
        && (mode & WORLD_WRITE == 0 || sticky)
        && (mode & GROUP_WRITE == 0 || sticky || group == ADMIN_GROUP)
}

#[cfg(test)]
#[path = "directory_trust_tests.rs"]
mod tests;
