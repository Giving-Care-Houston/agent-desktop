//! Which file stems are this tool's own binary.
//!
//! A platform spawns a renderer only from the CLI's own image, and a Windows
//! client hands controls only to a pipe server running that image. Both read
//! their answer here, so what may be forked and what may be trusted cannot
//! drift apart.
//!
//! The release archives ship the CLI as `agent-desktop`. The npm package keeps
//! it under its per-platform name, `agent-desktop-<os>-<arch>`, and its
//! launcher runs that file, so an npm install never runs an image called
//! `agent-desktop`. Those exact names are accepted for the platform they were
//! built for and nothing else: a suffix that is merely close, or one that
//! belongs to another platform, is a stranger.

/// The stem of the CLI as a release archive ships it.
pub const RENDERER_IMAGE_STEM: &str = "agent-desktop";

const NPM_PLATFORMS: [&str; 3] = ["darwin", "linux", "win32"];

const NPM_ARCHITECTURES: [&str; 2] = ["x64", "arm64"];

/// Whether `stem` names this tool's own binary on the npm platform `npm_os`
/// (`darwin`, `linux` or `win32`; any other value accepts only the canonical stem). The comparison is exact; a caller on a
/// case-insensitive file system folds case before asking.
pub fn is_renderer_image_stem(stem: &str, npm_os: &str) -> bool {
    if stem == RENDERER_IMAGE_STEM {
        return true;
    }
    if !NPM_PLATFORMS.contains(&npm_os) {
        return false;
    }
    stem.strip_prefix(RENDERER_IMAGE_STEM)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_prefix(npm_os))
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|architecture| NPM_ARCHITECTURES.contains(&architecture))
}

#[cfg(test)]
#[path = "renderer_image_tests.rs"]
mod tests;
