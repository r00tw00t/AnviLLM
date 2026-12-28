//! Which calls may run at once and which have to ask.

use std::collections::HashSet;

use super::added::is_added;
use super::catalog::{OPEN_FILE, READING, REACT, RUN_COMMAND, VERIFY_FILE, WRITE_FILE};
use super::opening::{is_looked_at, opening, Opening};
use super::Call;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Default,
    Auto,
    Yolo,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Default, Self::Auto, Self::Yolo];

    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Auto,
            Self::Auto => Self::Yolo,
            Self::Yolo => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Auto => "Auto",
            Self::Yolo => "YOLO",
        }
    }

    /// `untrusted` as in `Approvals`.
    pub fn explanation(self, untrusted: bool) -> &'static str {
        match self {
            Self::Default => "asks before every tool",
            Self::Auto if untrusted => "asks every time, because of the added content",
            Self::Auto => "asks only before risky actions",
            Self::Yolo => "asks only before opening programs",
        }
    }
}

/// The mode, and what the user allowed for the rest of the chat.
#[derive(Default)]
pub struct Approvals {
    pub mode: Mode,
    /// The chat holds something from outside, such as a file. Text in it could try to
    /// steer the model, so only YOLO runs tools without asking.
    pub untrusted: bool,
    allowed: HashSet<String>,
}

impl Approvals {
    pub fn may_run(&self, call: &Call) -> bool {
        let allowed = || remember_as(call).is_some_and(|key| self.allowed.contains(&key));
        match self.mode {
            _ if call.tool.name == REACT => true,
            _ if call.tool.name == OPEN_FILE => self.may_open(call, opening()),
            Mode::Yolo => true,
            _ if self.untrusted => false,
            Mode::Auto => !is_risky(call) || allowed(),
            Mode::Default => allowed(),
        }
    }

    /// The setting decides, not the mode. What could run is asked about even in YOLO.
    fn may_open(&self, call: &Call, opening: Opening) -> bool {
        match remember_as(call) {
            None => false,
            Some(_) if self.mode == Mode::Yolo => true,
            Some(_) if self.untrusted => false,
            Some(key) => opening == Opening::Auto || self.allowed.contains(&key),
        }
    }

    pub fn allow_for_chat(&mut self, call: &Call) {
        self.allowed.extend(remember_as(call));
    }

    /// Another chat starts with no permissions.
    pub fn forget(&mut self) {
        self.allowed.clear();
    }
}

/// What "Allow for this chat" does for a call.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lasting {
    /// Every tool that only reads in the project's folder.
    Reading,
    /// Only this check or this program.
    Same,
    /// This call has to be looked at every time.
    Never,
    /// The chat holds something from outside, so every call has to be.
    Untrusted,
}

pub fn lasting(call: &Call, untrusted: bool) -> Lasting {
    match remember_as(call) {
        None => Lasting::Never,
        Some(_) if untrusted => Lasting::Untrusted,
        Some(_) if READING.contains(&call.tool.name) => Lasting::Reading,
        Some(_) => Lasting::Same,
    }
}

/// Under which name a permission is remembered: one for all reading. `None` for calls that must be looked at every
/// time: changes to files, cargo and rustc, which can run any code in the project, opening what could run, and tools of other programs.
fn remember_as(call: &Call) -> Option<String> {
    if call.tool.changes_files || is_added(call.tool) {
        return None;
    }
    if READING.contains(&call.tool.name) {
        return Some("reading".to_owned());
    }
    if call.tool.name == OPEN_FILE && !is_looked_at(call.get("path").unwrap_or_default()) {
        return None;
    }
    if call.tool.name != RUN_COMMAND {
        return Some(call.tool.name.to_owned());
    }
    let program = program(call)?;
    // Two calls of rustc are enough to run code: one builds a macro, the next one uses it.
    (!["cargo", "rustc"].contains(&program.as_str())).then(|| format!("{RUN_COMMAND} {program}"))
}

/// Calls that Auto still asks about.
fn is_risky(call: &Call) -> bool {
    match call.tool.name {
        _ if is_added(call.tool) => true,
        // A compiler too: rustc can build a macro and then runs it while it compiles the next file.
        VERIFY_FILE | RUN_COMMAND => true,
        WRITE_FILE if call.get("part").map(str::trim) == Some("last") => true,
        _ => call.tool.changes_files && is_sensitive(call.get("path").unwrap_or_default()),
    }
}

fn program(call: &Call) -> Option<String> {
    let program = call.command()?.first()?.to_lowercase();
    Some(program.strip_suffix(".exe").unwrap_or(&program).to_owned())
}

/// Files that decide what gets built or run, so a change to one can run code later.
fn is_sensitive(path: &str) -> bool {
    const NAMES: [&str; 7] = [
        "build.rs",
        "build.ps1",
        "bench.ps1",
        "cargo.toml",
        "config.toml",
        "config.example.toml",
        "rust-toolchain.toml",
    ];
    // Windows opens the same file for `Build.RS`, `build.rs.` and `build.rs::$DATA`.
    if path.contains(':') {
        return true;
    }
    let path = path.to_lowercase().replace('\\', "/");
    // `a/./b` and `a//b` are `a/b`.
    let parts: Vec<_> = path.split('/').map(|part| part.trim_end_matches(['.', ' '])).filter(|part| !part.is_empty()).collect();
    let Some(name) = parts.last() else {
        return true;
    };
    NAMES.contains(name)
        || [".ps1", ".bat", ".cmd"].iter().any(|ending| name.ends_with(ending))
        || parts.iter().any(|part| [".git", ".cargo"].contains(part))
        || parts.ends_with(&[".vscode", "tasks.json"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_ask_even_when_everything_else_opens() {
        let open = |path: &str| Call::known(OPEN_FILE, vec![("path".to_owned(), path.to_owned())]).unwrap();
        let (page, program) = (open("a.html"), open("a.bat"));
        let mut approvals = Approvals::default();
        for mode in [Mode::Default, Mode::Auto] {
            approvals.mode = mode;
            assert!(approvals.may_open(&page, Opening::Auto) && !approvals.may_open(&page, Opening::Ask));
        }
        approvals.untrusted = true;
        assert!(!approvals.may_open(&page, Opening::Auto));
        approvals.untrusted = false;
        approvals.allow_for_chat(&program);
        approvals.allow_for_chat(&page);
        assert!(approvals.may_open(&page, Opening::Ask));
        for mode in [Mode::Default, Mode::Auto, Mode::Yolo] {
            approvals.mode = mode;
            assert!(!approvals.may_open(&program, Opening::Auto));
        }
        assert_eq!(lasting(&program, false), Lasting::Never);
    }
}
