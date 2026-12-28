//! Long documents that the user has added to the chat. They can lie anywhere on the computer, and the tools may
//! read exactly these besides the project's folder, under names such as `added/report.pdf`. Never change them.

use std::path::{Path, PathBuf};

/// No real folder. It wins over one with this name in the project.
const FOLDER: &str = "added/";

#[cfg(not(test))]
fn with<T>(work: impl FnOnce(&mut Vec<PathBuf>) -> T) -> T {
    use std::sync::{Mutex, PoisonError};
    static LENT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    work(&mut LENT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tests run side by side.
#[cfg(test)]
fn with<T>(work: impl FnOnce(&mut Vec<PathBuf>) -> T) -> T {
    thread_local!(static LENT: std::cell::RefCell<Vec<PathBuf>> = std::cell::RefCell::default());
    LENT.with_borrow_mut(work)
}

/// These, and no others, from now on.
pub fn lend(mut paths: Vec<PathBuf>) {
    paths.sort();
    paths.dedup();
    with(|lent| *lent = paths);
}

/// What the model calls it.
pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name: String = name.chars().map(|letter| if super::hidden::is_hidden(letter) || "<>\"".contains(letter) { '_' } else { letter }).collect();
    format!("{FOLDER}{name}")
}

/// `None` when the name is of no such document.
pub fn find(wanted: &str) -> Option<Result<PathBuf, String>> {
    let wanted = wanted.replace('\\', "/");
    let wanted = wanted.trim_start_matches("./");
    let mut found = with(|lent| lent.iter().filter(|path| name(path) == wanted).cloned().collect::<Vec<_>>());
    match found.len() {
        0 => None,
        1 => found.pop().map(Ok),
        _ => Some(Err(format!("The user added several files called {wanted}. Ask them to rename one and add it again."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_lent_is_found() {
        lend(vec!["/a/one.pdf".into(), "/a/two.pdf".into(), "/b/two.pdf".into(), "/a/one.pdf".into()]);
        assert_eq!(find("added/one.pdf"), Some(Ok("/a/one.pdf".into())));
        assert_eq!(find(r".\added\one.pdf"), Some(Ok("/a/one.pdf".into())));
        assert!(find("added/two.pdf").unwrap().is_err());
        for other in ["one.pdf", "added/three.pdf", "added/../a/one.pdf", "added/"] {
            assert_eq!(find(other), None);
        }
        lend(Vec::new());
        assert_eq!(find("added/one.pdf"), None);
    }
}
