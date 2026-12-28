//! `search_file`: lines that match, in one file or all files of a folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use regex_lite::{Regex, RegexBuilder};

use super::look::{shorten, MOST_LETTERS};
use super::{place, readable};
use crate::tools::Call;

const MOST_FILES: usize = 5_000;
const MOST_HITS: usize = 60;
const LONGEST_LINE: usize = 200;
const LARGEST_FILE: u64 = 1024 * 1024;
/// Reading a PDF or Word file can take seconds. The one that a path names is always read.
const MOST_DOCUMENTS: usize = 20;
/// Made by tools, large, and never what the model looks for.
const SKIPPED: [&str; 5] = [".git", "target", "node_modules", "__pycache__", ".venv"];

pub fn search(call: &Call, folder: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let wanted = call.get("pattern").unwrap_or_default();
    if wanted.is_empty() {
        return Err("pattern is empty.".to_owned());
    }
    let literal = call.get("literal").is_some_and(|value| value.trim() == "true");
    let escaped = regex_lite::escape(wanted);
    let pattern = RegexBuilder::new(if literal { &escaped } else { wanted })
        .build()
        .map_err(|error| format!("The pattern is not valid: {error}. For plain text, use literal."))?;

    let place = readable::find(folder, call.get("path").unwrap_or("."))?;
    let root = place::existing(folder, ".")?.path;
    let mut hits = Hits { pattern, lines: Vec::new(), letters: 0, full: false };
    let (mut files, mut documents, mut left_out, mut unread) = (0, 0, 0, 0);
    let mut waiting = vec![place.path.clone()];
    while let Some(path) = waiting.pop() {
        if cancel.load(Ordering::Relaxed) || hits.full || files == MOST_FILES {
            break;
        }
        if path.is_dir() {
            waiting.extend(inside(&path));
            continue;
        }
        files += 1;
        let document = readable::is_document(&path);
        documents += usize::from(document);
        if document && documents > MOST_DOCUMENTS {
            left_out += 1;
        } else if document || path.metadata().is_ok_and(|info| info.len() <= LARGEST_FILE) {
            let name = path.strip_prefix(&root).map_or(place.name.clone(), |name| name.to_string_lossy().replace('\\', "/"));
            match hits.look_in(&path, &name, cancel) {
                // One that was asked for by its name must not count as empty.
                Err(reason) if document && path == place.path => return Err(reason),
                Err(_) if document => unread += 1,
                _ => {}
            }
        }
    }
    if hits.full {
        hits.lines.push("[There are more. Use a more exact pattern or a path.]".to_owned());
    } else if files == MOST_FILES {
        hits.lines.push(format!("[Stopped after {MOST_FILES} files. Use a path.]"));
    }
    let mut note = String::new();
    if left_out > 0 {
        note += &format!("\n[{left_out} more PDF or Word files were not searched. Search in one of them with path.]");
    }
    if unread > 0 {
        note += &format!("\n[{unread} PDF or Word files could not be read.]");
    }
    match hits.lines.is_empty() {
        true => Ok(format!("Nothing found in {} files.{note}", files - left_out - unread)),
        false => Ok(hits.lines.join("\n") + &note),
    }
}

/// What is in a folder, last name first because the list is taken from its end. Links are left
/// out, so nothing outside the project folder is read.
fn inside(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<_> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir() || kind.is_file()))
        .filter(|entry| !SKIPPED.iter().any(|skipped| entry.file_name() == *skipped))
        .map(|entry| entry.path())
        .collect();
    paths.sort_by(|a, b| b.cmp(a));
    paths
}

struct Hits {
    pattern: Regex,
    lines: Vec<String>,
    letters: usize,
    full: bool,
}

impl Hits {
    fn look_in(&mut self, path: &Path, name: &str, cancel: &AtomicBool) -> Result<(), String> {
        let file = readable::load(path, name, cancel)?;
        for (at, line) in file.text.lines().enumerate() {
            if !self.pattern.is_match(line) {
                continue;
            }
            let hit = format!("{name}:{}: {}", at + 1, shorten(line.trim(), LONGEST_LINE));
            self.letters += hit.len();
            if self.lines.len() == MOST_HITS || self.letters > MOST_LETTERS {
                self.full = true;
                return Ok(());
            }
            self.lines.push(hit);
        }
        Ok(())
    }
}
