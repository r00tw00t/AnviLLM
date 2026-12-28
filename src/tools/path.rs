//! Keeps file tools inside the project's folder.
//!
//! This looks at the words of a path only. The real tools also follow links on the disk, in
//! `real/place.rs`.

use super::added::is_added;
use super::hidden::is_hidden;
use super::Call;

/// Names that mean a device on Windows, in any folder and with any ending.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Why the call may not run, written for the model.
pub fn refuse(call: &Call) -> Option<String> {
    if is_added(call.tool) {
        // It works where its own program does, and the user is told so.
        return None;
    }
    ["path", "cwd"].into_iter().filter_map(|name| call.get(name)).find_map(|path| {
        let reason = problem(path)?;
        Some(format!("{path} can't be used: {reason}. Use a path inside the project folder."))
    })
}

/// What is wrong with the words of a path, seen from the folder it must stay in.
pub fn problem(path: &str) -> Option<&'static str> {
    if path.trim().is_empty() {
        return Some("it is empty");
    }
    if path.trim_start().starts_with(['/', '\\', '~']) || path.contains(':') {
        return Some("it doesn't start in the project folder");
    }
    if path.contains(|c: char| is_hidden(c) || "<>\"|?*".contains(c)) {
        return Some("it has letters that no file name has");
    }
    path.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").find_map(|part| {
        if part.trim() == ".." {
            Some("it leaves the project folder")
        } else if part.ends_with(['.', ' ']) {
            // Windows drops these, so the name would mean another file than it says.
            Some("a name ends in a dot or a space")
        } else if is_device(part) {
            Some("it is the name of a device")
        } else if is_short_name(part) {
            Some("short names like PROGRA~1 hide the real name")
        } else {
            None
        }
    })
}

pub fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    // Windows counts the small raised digits as numbers too.
    let numbered = |rest: &str| {
        let mut letters = rest.chars();
        letters.next().is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c))
            && letters.next().is_none()
    };
    DEVICES.contains(&stem.as_str()) || port.is_some_and(numbered)
}

fn is_short_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    stem.rsplit_once('~').is_some_and(|(base, number)| {
        !base.is_empty() && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::problem;

    #[test]
    fn paths_stay_in_the_folder() {
        for path in [".", "src/main.rs", "./a b/c.txt", "src\\main.rs", ".gitignore", "console.rs", "~backup"] {
            assert_eq!(problem(path).is_some(), path.starts_with('~'), "{path}");
        }
        for path in [
            "", " ", "/etc/passwd", "\\\\server\\share", "C:\\Windows", "c:file", "../secret",
            "src/../../secret", "src\\..\\..\\x", ".. /x", "a.txt:stream", "NUL", "src/con.txt",
            "COM1", "lpt9.log", "com²", "PROGRA~1/x", "build.rs.", "build.rs ", "a\0b", "~/x",
            "a\u{202E}sr.exe", "a\u{200B}.rs",
        ] {
            assert!(problem(path).is_some(), "{path}");
        }
    }
}
