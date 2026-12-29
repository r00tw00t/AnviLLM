//! Paths without the user's name. A saved chat is often shared, and `C:\Users\name` says who wrote
//! it. Paths in the chat's folder begin there, and the user's own folder becomes `~`.

use std::path::{Component, Path, PathBuf};

#[derive(Default)]
pub struct Private {
    /// Parts of a path, and what stands for it. The longest path is first.
    known: Vec<(Vec<char>, &'static str)>,
}

fn is_separator(letter: char) -> bool {
    letter == '/' || letter == '\\'
}

/// Windows doesn't tell large letters from small ones. Elsewhere it does no harm.
fn same(a: char, b: char) -> bool {
    a == b || (is_separator(a) && is_separator(b)) || a.to_lowercase().eq(b.to_lowercase())
}

impl Private {
    pub fn new(home: Option<PathBuf>, folder: Option<PathBuf>) -> Self {
        let mut known = Vec::new();
        for (path, sign) in [(folder, "."), (home, "~")] {
            // A whole disk is no secret, and would be found everywhere.
            if let Some(path) = path.filter(|path| has_a_name(path)) {
                known.extend(ways_to_write(&path.to_string_lossy()).map(|way| (way, sign)));
            }
        }
        // The folder can also be around the user's own one.
        known.sort_by_key(|(path, _): &(Vec<char>, _)| std::cmp::Reverse(path.len()));
        Self { known }
    }

    pub fn shorten(&self, text: &str) -> String {
        let letters: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while at < letters.len() {
            let found = self.known.iter().find_map(|(path, sign)| Some((ends(&letters, at, path)?, *sign)));
            let Some((end, sign)) = found else {
                out.push(letters[at]);
                at += 1;
                continue;
            };
            at = end;
            // "./src/main.rs" is only "src/main.rs".
            let inside = letters[at..].iter().position(|letter| !is_separator(*letter)).unwrap_or(0);
            let name = letters.get(at + inside).is_some_and(|letter| letter.is_alphanumeric() || "._".contains(*letter));
            match sign == "." && inside > 0 && name {
                true => at += inside,
                false => out.push_str(sign),
            }
        }
        out
    }
}

fn has_a_name(path: &Path) -> bool {
    path.components().any(|part| matches!(part, Component::Normal(_)))
}

/// `C:\Users\me` is also `/c/Users/me` and `/mnt/c/Users/me` for programs that come from Linux.
fn ways_to_write(path: &str) -> impl Iterator<Item = Vec<char>> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path).trim_end_matches(is_separator);
    let mut ways = vec![path.to_owned()];
    if let Some((drive, rest)) = path.split_once(':').filter(|(drive, _)| drive.len() == 1) {
        ways.extend([format!("/mnt/{drive}{rest}"), format!("/{drive}{rest}")]);
    }
    ways.into_iter().map(|way| way.chars().collect())
}

/// Where `path` ends in the text, if it begins at `at`. One separator may be written as several, as
/// in `C:\\Users`.
fn ends(text: &[char], at: usize, path: &[char]) -> Option<usize> {
    let mut end = at;
    let mut part = 0;
    while part < path.len() {
        if is_separator(path[part]) {
            if !is_separator(*text.get(end)?) {
                return None;
            }
            end += 1;
            while text.get(end).is_some_and(|letter| is_separator(*letter)) {
                end += 1;
            }
            part += 1;
            while path.get(part).is_some_and(|letter| is_separator(*letter)) {
                part += 1;
            }
            continue;
        }
        if !same(*text.get(end)?, path[part]) {
            return None;
        }
        end += 1;
        part += 1;
    }
    // `C:\Users\anna` is not in `C:\Users\ann`, and `/mnt/home/me` is not `/home/me`.
    let longer = match text.get(end) {
        Some(letter) if letter.is_alphanumeric() || matches!(letter, '_' | '-') => true,
        Some('.') => text.get(end + 1).is_some_and(|next| next.is_alphanumeric() || matches!(next, '_' | '-')),
        _ => false,
    };
    let before = text[..at].iter().rev().take_while(|letter| !letter.is_whitespace() && !"\"'`:=;,".contains(**letter));
    let deeper = is_separator(path[0]) && at > 0 && text[at - 1].is_alphanumeric() && before.copied().any(is_separator);
    (!longer && !deeper).then_some(end)
}
