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
        return with_ending(named).ok_or_else(|| match candidates(named).any(|path| path.is_file()) {
            true => format!("{command} is not executable."),
            false => format!("{command} is not there."),
        });
    }
    if named.components().count() > 1 {
        return Err(format!("{command} needs its whole path, from the drive or from / on."));
    }
    // One that depends on where AnviLLM was started could be anybody's.
    folders.filter(|folder| folder.is_absolute()).find_map(|folder| with_ending(&folder.join(command)))
        .ok_or_else(|| format!("{command} was not found. Install it, or write its whole path."))
}

fn with_ending(path: &Path) -> Option<PathBuf> {
    candidates(path).find(|path| usable(path))
}

fn candidates(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let known = path.extension().and_then(|ending| ending.to_str()).is_some_and(|ending| ENDINGS.contains(&ending.to_lowercase().as_str()));
    let tries = ENDINGS.iter().filter(move |_| !known).map(move |ending| {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(ending);
        PathBuf::from(name)
    });
    // Beside `npx.cmd` lies a file `npx` for other systems, so the plain name comes last.
    tries.chain([path.to_owned()])
}

/// On Unix a file that cannot run must not hide a later one that can.
fn usable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        return path.metadata().is_ok_and(|info| info.permissions().mode() & 0o111 != 0);
    }
    #[cfg(not(unix))]
    true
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
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(folder.join("npx"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let look = |command: &str| find_in(command, [PathBuf::from("."), folder.clone()].into_iter());
        assert_eq!(look("npx").unwrap(), folder.join(file));
        assert_eq!(look(folder.join("npx").to_str().unwrap()).unwrap(), folder.join(file));
        assert!(look("uvx").unwrap_err().contains("not found") && look("a/b").unwrap_err().contains("whole path"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_candidate_that_cannot_run_is_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("anvillm-mcp-path-{}", crate::storage::new_id()));
        let (first, second) = (root.join("first"), root.join("second"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let (plain, runnable) = (first.join("srv"), second.join("srv"));
        std::fs::write(&plain, "").unwrap();
        std::fs::write(&runnable, "").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&runnable, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_in("srv", [first, second].into_iter()).unwrap(), runnable);
        let why = find_in(plain.to_str().unwrap(), [].into_iter()).unwrap_err();
        assert!(why.contains("not executable"), "{why}");
        std::fs::remove_dir_all(root).unwrap();
    }
}
