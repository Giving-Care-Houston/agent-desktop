//! What a served command may do, for surfaces that list commands as tools.

/// Whether some invocation of a command changes nothing. `ReadOnly` commands can be served by a read-only
/// server, which then refuses any call that `Commands::is_mutating` says would change something, such as a
/// screenshot with an output path. `Mutating` commands change something in every invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandAccess {
    ReadOnly,
    Mutating,
}

/// The access of the command at `path`, the words after the binary name. A command no rule names is
/// `Mutating`, so a new command stays off a read-only server until it is classified; a test compares every rule
/// with `Commands::is_mutating`.
pub(crate) fn command_access(path: &[String]) -> CommandAccess {
    let words = path.iter().map(String::as_str).collect::<Vec<_>>();
    match words.as_slice() {
        [
            "snapshot" | "find" | "get" | "is" | "wait" | "status" | "version" | "screenshot"
            | "permissions" | "clipboard-get" | "list-windows" | "list-displays" | "list-apps"
            | "list-surfaces" | "list-notifications",
        ]
        | ["skills", ..]
        | ["session", "list"]
        | ["trace", "show"]
        | ["sandbox", "list" | "status"] => CommandAccess::ReadOnly,
        _ => CommandAccess::Mutating,
    }
}
