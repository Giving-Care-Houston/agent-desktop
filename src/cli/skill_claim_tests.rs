use clap::CommandFactory;
use std::collections::BTreeSet;
use std::path::Path;

use super::Cli;

const SKILLS: &[(&str, &str)] = &[
    (
        "skills/agent-desktop/SKILL.md",
        include_str!("../../skills/agent-desktop/SKILL.md"),
    ),
    (
        "skills/agent-desktop-macos/SKILL.md",
        include_str!("../../skills/agent-desktop-macos/SKILL.md"),
    ),
    (
        "skills/agent-desktop-windows/SKILL.md",
        include_str!("../../skills/agent-desktop-windows/SKILL.md"),
    ),
    (
        "skills/agent-desktop-linux/SKILL.md",
        include_str!("../../skills/agent-desktop-linux/SKILL.md"),
    ),
    (
        "skills/agent-desktop-ffi/SKILL.md",
        include_str!("../../skills/agent-desktop-ffi/SKILL.md"),
    ),
    (
        "skills/agent-desktop-ffi/references/build-and-link.md",
        include_str!("../../skills/agent-desktop-ffi/references/build-and-link.md"),
    ),
    (
        "skills/agent-desktop-ffi/references/error-handling.md",
        include_str!("../../skills/agent-desktop-ffi/references/error-handling.md"),
    ),
    (
        "skills/agent-desktop-ffi/references/ownership.md",
        include_str!("../../skills/agent-desktop-ffi/references/ownership.md"),
    ),
    (
        "skills/agent-desktop-ffi/references/threading.md",
        include_str!("../../skills/agent-desktop-ffi/references/threading.md"),
    ),
];

const FFI_HEADER: &str = include_str!("../../crates/ffi/include/agent_desktop.h");

fn root_command() -> clap::Command {
    Cli::command().subcommand(crate::mcp::command())
}

fn long_flags() -> BTreeSet<String> {
    fn walk(command: &clap::Command, flags: &mut BTreeSet<String>) {
        for argument in command.get_arguments() {
            if let Some(long) = argument.get_long() {
                flags.insert(format!("--{long}"));
            }
        }
        for subcommand in command.get_subcommands() {
            walk(subcommand, flags);
        }
    }
    let mut flags = BTreeSet::new();
    walk(&root_command(), &mut flags);
    flags
}

fn top_level_commands() -> BTreeSet<String> {
    root_command()
        .get_subcommands()
        .map(|command| command.get_name().to_owned())
        .filter(|name| name != "help")
        .collect()
}

#[test]
fn every_agent_desktop_invocation_names_a_real_command() {
    let commands = top_level_commands();
    let mut unknown = Vec::new();
    for (path, body) in SKILLS {
        for marker in body.match_indices("`agent-desktop ") {
            let rest = &body[marker.0 + "`agent-desktop ".len()..];
            let token = rest
                .split(|character: char| character.is_whitespace() || character == '`')
                .next()
                .unwrap_or("");
            if token.is_empty() || token.starts_with('-') || token.starts_with('<') {
                continue;
            }
            if !commands.contains(token) {
                unknown.push(format!("{path}: agent-desktop {token}"));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "skills name commands the CLI does not have:\n{}",
        unknown.join("\n")
    );
}

#[test]
fn every_flag_in_a_skill_exists_in_the_cli() {
    let flags = long_flags();
    let external = ["--profile", "--force-renderer-accessibility"];
    let mut unknown = Vec::new();
    for (path, body) in SKILLS {
        let mut rest = *body;
        while let Some(at) = rest.find("`--") {
            rest = &rest[at + 1..];
            let token = rest
                .split(|character: char| {
                    character.is_whitespace() || character == '`' || character == '='
                })
                .next()
                .unwrap_or("");
            if token.len() > 2
                && !matches!(token, "--help" | "--version")
                && !external.contains(&token)
                && !flags.contains(token)
            {
                unknown.push(format!("{path}: {token}"));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "skills name flags the CLI does not accept:\n{}",
        unknown.join("\n")
    );
}

#[test]
fn every_ad_symbol_in_an_ffi_skill_exists_in_the_header() {
    let mut missing = Vec::new();
    for (path, body) in SKILLS.iter().filter(|(path, _)| path.contains("ffi")) {
        let mut rest = *body;
        while let Some(at) = rest.find("`ad_") {
            rest = &rest[at + 1..];
            let token = rest
                .split(|character: char| {
                    character.is_whitespace()
                        || character == '`'
                        || character == '('
                        || character == ')'
                        || character == ','
                })
                .next()
                .unwrap_or("")
                .trim_end_matches(['.', ';', ':']);
            if token.contains(['*', '{', '}']) || token.is_empty() {
                continue;
            }
            if !FFI_HEADER.contains(token) {
                missing.push(format!("{path}: {token}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "FFI skills name symbols the header does not export:\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_repo_path_in_a_skill_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repository root");
    let mut missing = Vec::new();
    for (path, body) in SKILLS {
        let mut rest = *body;
        while let Some(at) = rest.find('`') {
            rest = &rest[at + 1..];
            let end = rest.find('`').unwrap_or(rest.len());
            let token = &rest[..end];
            let token = token.split(':').next().unwrap_or(token);
            if !["crates/", "src/", "docs/", "scripts/", "tests/", "apps/"]
                .iter()
                .any(|prefix| token.starts_with(prefix))
            {
                continue;
            }
            if token
                .chars()
                .any(|character| matches!(character, '<' | '>' | '*' | '{' | '}' | '|'))
                || token.contains(' ')
            {
                continue;
            }
            if !root.join(token).exists() {
                missing.push(format!("{path}: {token}"));
            }
            rest = &rest[end.min(rest.len())..];
        }
    }
    assert!(
        missing.is_empty(),
        "skills name paths the repository does not have:\n{}",
        missing.join("\n")
    );
}
