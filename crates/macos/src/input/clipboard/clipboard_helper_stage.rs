use agent_desktop_core::{AdapterError, ErrorCode};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::clipboard_helper_identity::HelperIdentity;
use super::clipboard_helper_protocol as protocol;

const GROUP_WRITE: u32 = 0o020;
const WORLD_WRITE: u32 = 0o002;
const STICKY: u32 = 0o1000;

/// An executable helper path that is safe to spawn: the original path when no
/// shared directory can swap it, or a verified copy inside a private 0o700
/// directory when another principal could rename the entry.
pub(crate) struct PreparedHelper {
    path: PathBuf,
    staged_directory: Option<PathBuf>,
    original: Option<HelperIdentity>,
}

impl PreparedHelper {
    pub(crate) fn from_identity(identity: HelperIdentity) -> Result<Self, AdapterError> {
        let mut source = identity.open_verified()?;
        if identity.requires_staging() {
            let directory = private_staging_dir()?;
            match stage_open_file(&mut source, &directory) {
                Ok(path) => Ok(Self {
                    path,
                    staged_directory: Some(directory),
                    original: None,
                }),
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&directory);
                    Err(error)
                }
            }
        } else {
            Ok(Self {
                path: identity.path.clone(),
                staged_directory: None,
                original: Some(identity),
            })
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn revalidate(&self) -> Result<(), AdapterError> {
        if let Some(original) = &self.original {
            return original.revalidate();
        }
        if let Some(directory) = &self.staged_directory {
            verify_private_directory(directory)?;
        }
        let metadata = std::fs::symlink_metadata(&self.path).map_err(stage_io)?;
        let euid = unsafe { libc::geteuid() };
        if metadata.file_type().is_file()
            && metadata.uid() == euid
            && metadata.mode() & 0o777 == 0o700
        {
            Ok(())
        } else {
            Err(stage_error("Staged helper identity changed during launch"))
        }
    }
}

impl Drop for PreparedHelper {
    fn drop(&mut self) {
        if let Some(directory) = self.staged_directory.take() {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_dir(&directory);
        }
    }
}

fn private_staging_dir() -> Result<PathBuf, AdapterError> {
    let base = staging_base()?;
    for _ in 0..16 {
        let directory = base.join(format!("agent-desktop-helper-{}", random_hex()?));
        match std::fs::DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => {
                let verified =
                    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                        .map_err(stage_io)
                        .and_then(|()| verify_private_directory(&directory));
                if let Err(error) = verified {
                    let _ = std::fs::remove_dir(&directory);
                    return Err(error);
                }
                return Ok(directory);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(stage_io(error)),
        }
    }
    Err(stage_error(
        "Could not create a unique private helper staging directory",
    ))
}

fn staging_base() -> Result<PathBuf, AdapterError> {
    let temporary = std::env::temp_dir();
    if is_safe_base(&temporary) {
        return Ok(temporary);
    }
    if let Ok(root) = agent_desktop_core::session::agent_desktop_dir()
        && std::fs::create_dir_all(&root).is_ok()
        && is_safe_base(&root)
    {
        return Ok(root);
    }
    Err(stage_error(
        "No private directory is available to stage the clipboard helper",
    ))
}

fn is_safe_base(path: &Path) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let euid = unsafe { libc::geteuid() };
    canonical.ancestors().all(|ancestor| {
        let Ok(metadata) = std::fs::symlink_metadata(ancestor) else {
            return false;
        };
        let owner = metadata.uid();
        let mode = metadata.mode();
        metadata.file_type().is_dir()
            && (owner == 0 || owner == euid)
            && (mode & (GROUP_WRITE | WORLD_WRITE) == 0 || mode & STICKY != 0)
    })
}

fn verify_private_directory(path: &Path) -> Result<(), AdapterError> {
    let metadata = std::fs::symlink_metadata(path).map_err(stage_io)?;
    let euid = unsafe { libc::geteuid() };
    if metadata.file_type().is_dir() && metadata.uid() == euid && metadata.mode() & 0o777 == 0o700 {
        Ok(())
    } else {
        Err(stage_error(format!(
            "Staging directory {} is writable by another principal",
            path.display()
        )))
    }
}

fn stage_open_file(source: &mut std::fs::File, directory: &Path) -> Result<PathBuf, AdapterError> {
    let expected = source.metadata().map_err(stage_io)?.len();
    let final_path = directory.join(protocol::HELPER_BASENAME);
    let temporary = directory.join(format!(".stage-{}", random_hex()?));
    let mut destination = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
    {
        Ok(file) => file,
        Err(error) => return Err(stage_io(error)),
    };
    let staged = match std::io::copy(source, &mut destination) {
        Ok(staged) => staged,
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            return Err(stage_io(error));
        }
    };
    if staged != expected {
        let _ = std::fs::remove_file(&temporary);
        return Err(stage_error(
            "Staged helper length does not match the verified helper",
        ));
    }
    if let Err(error) = destination.set_permissions(std::fs::Permissions::from_mode(0o700)) {
        drop(destination);
        let _ = std::fs::remove_file(&temporary);
        return Err(stage_io(error));
    }
    drop(destination);
    match std::fs::rename(&temporary, &final_path) {
        Ok(()) => Ok(final_path),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(stage_io(error))
        }
    }
}

fn random_hex() -> Result<String, AdapterError> {
    let mut bytes = [0_u8; 16];
    if unsafe { getentropy(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
        return Err(stage_error(format!(
            "Generate a staging name: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn stage_io(error: std::io::Error) -> AdapterError {
    stage_error(error.to_string())
}

fn stage_error(detail: impl Into<String>) -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionNotSupported,
        "The packaged macOS clipboard helper could not be staged",
    )
    .with_platform_detail(detail)
    .with_details(serde_json::json!({
        "kind": "clipboard_helper_staging_failed",
        "helper": protocol::HELPER_BASENAME,
    }))
    .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

unsafe extern "C" {
    fn getentropy(buffer: *mut std::ffi::c_void, length: usize) -> i32;
}

#[cfg(test)]
#[path = "clipboard_helper_stage_tests.rs"]
mod tests;
