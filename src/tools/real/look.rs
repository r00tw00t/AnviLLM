//! `read_file` and `list_dir`.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::{number, place, readable};
use crate::tools::Call;

/// Letters in one result, about 2,500 tokens. The model asks again if it needs more, and long
/// results don't fill its context.
pub const MOST_LETTERS: usize = 8_000;
const LONGEST_LINE: usize = 1_000;
const MOST_ENTRIES: usize = 300;

pub fn read(call: &Call, folder: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let place = readable::find(folder, call.get("path").unwrap_or_default())?;
    let file = readable::load(&place.path, &place.name, cancel)?;
    let lines: Vec<_> = file.text.lines().collect();
    if lines.is_empty() {
        return Ok("The file is empty.".to_owned());
    }
    let first = number(call, "offset")?.unwrap_or(1).max(1);
    let limit = number(call, "limit")?.unwrap_or(usize::MAX);
    if first > lines.len() {
        return Err(format!("{} has only {} lines.", place.name, lines.len()));
    }
    let mut result = String::new();
    let mut last = first - 1;
    for line in lines.iter().skip(first - 1).take(limit) {
        let line = shorten(line, LONGEST_LINE);
        if result.len() + line.len() > MOST_LETTERS {
            break;
        }
        last += 1;
        result.push_str(&format!("{last:>4}  {line}\n"));
    }
    if last < lines.len() {
        let total = lines.len();
        result.push_str(&format!("[Lines {first} to {last} of {total}. Go on with offset {}.]", last + 1));
    } else if file.more {
        result.push_str("[The file goes on, but no more of it can be read.]");
    }
    Ok(result.trim_end().to_owned())
}

pub fn list(call: &Call, folder: &Path) -> Result<String, String> {
    let place = place::existing(folder, call.get("path").unwrap_or("."))?;
    if !place.path.is_dir() {
        return Err(format!("{} is a file. Use read_file.", place.name));
    }
    let entries = std::fs::read_dir(&place.path).map_err(|error| error.to_string())?;
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Links are named, not followed.
        match entry.metadata() {
            Ok(info) if info.is_dir() => folders.push(format!("{name}/")),
            Ok(info) if info.is_file() => files.push(format!("{name}  {}", size(info.len()))),
            _ => files.push(format!("{name}  (link)")),
        }
    }
    folders.sort_by_key(|name| name.to_lowercase());
    files.sort_by_key(|name| name.to_lowercase());
    folders.append(&mut files);
    let left_out = folders.len().saturating_sub(MOST_ENTRIES);
    folders.truncate(MOST_ENTRIES);
    if folders.is_empty() {
        return Ok("The folder is empty.".to_owned());
    }
    if left_out > 0 {
        folders.push(format!("[{left_out} more]"));
    }
    Ok(folders.join("\n"))
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{} MB", bytes / 1_048_576),
    }
}

/// The start of a line that is too long to show.
pub fn shorten(line: &str, most: usize) -> String {
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}… [line cut]", &line[..end]),
        None => line.to_owned(),
    }
}
