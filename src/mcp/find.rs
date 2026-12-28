//! Where the program of a server is. Many are scripts such as `npx.cmd`, which Windows only finds with
//! their whole name.

use std::path::{Path, PathBuf};

/// In this order, as Windows does it.
const ENDINGS: &[&str] = if cfg!(windows) { &["com", "exe", "bat", "cmd"] } else { &[] };

pub fn find(command: &str) -> Result<PathBuf, String> {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    find_in(command, std::env::split_paths(&folders))
}

fn find_in(command: &str, folders: impl Iterator<Item = PathBuf>) -> Result<PathBuf, String> {
    let named = Path::new(command);
    if named.is_absolute() {
        return with_ending(named).ok_or_else(|| format!("{command} is not there."));
    }
    if named.components().count() > 1 {
        return Err(format!("{command} needs its whole path, from the drive or from / on."));
    }
    // One that depends on where AnviLLM was started could be anybody's.
    folders.filter(|folder| folder.is_absolute()).find_map(|folder| with_ending(&folder.join(command)))
        .ok_or_else(|| format!("{command} was not found. Install it, or write its whole path."))
}

fn with_ending(path: &Path) -> Option<PathBuf> {
    let known = path.extension().and_then(|ending| ending.to_str()).is_some_and(|ending| ENDINGS.contains(&ending.to_lowercase().as_str()));
    let tries = ENDINGS.iter().filter(|_| !known).map(|ending| {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(ending);
        PathBuf::from(name)
    });
    // Beside `npx.cmd` lies a file `npx` for other systems, so the plain name comes last.
    tries.chain([path.to_owned()]).find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_by_name_or_whole_path() {
        let folder = std::env::temp_dir().join(format!("anvillm-mcp-find-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = if cfg!(windows) { "npx.cmd" } else { "npx" };
        std::fs::write(folder.join("npx"), "").unwrap();
        std::fs::write(folder.join(file), "").unwrap();
        let look = |command: &str| find_in(command, [PathBuf::from("."), folder.clone()].into_iter());
        assert_eq!(look("npx").unwrap(), folder.join(file));
        assert_eq!(look(folder.join("npx").to_str().unwrap()).unwrap(), folder.join(file));
        assert!(look("uvx").unwrap_err().contains("not found") && look("a/b").unwrap_err().contains("whole path"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
