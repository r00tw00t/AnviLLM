//! Text files: reading them whole, and saving them without ever leaving half a file.

use std::path::Path;

use crate::documents::Kind;

/// Larger files are not something to read or change with these tools.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

pub struct Text {
    /// With `\n` at the end of lines, whatever the file has.
    pub text: String,
    /// The file ends its lines the Windows way.
    windows: bool,
    /// The file starts with an invisible mark for its encoding.
    marked: bool,
}

pub fn load(path: &Path, name: &str) -> Result<Text, String> {
    let info = path.metadata().map_err(|error| format!("{name}: {error}"))?;
    if info.is_dir() {
        return Err(format!("{name} is a folder. Use list_dir."));
    }
    if !info.is_file() {
        return Err(format!("{name} is not a normal file."));
    }
    if info.len() > MOST_BYTES {
        return Err(format!("{name} has {} MB, which is too large.", info.len() / 1024 / 1024));
    }
    if matches!(Kind::of(path), Some(Kind::Pdf | Kind::Word)) {
        return Err(format!("{name} is a PDF or Word file. read_file can read it, but nothing here can change it."));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{name}: {error}"))?;
    let text = String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'));
    let text = text.ok_or_else(|| format!("{name} is not a text file."))?;
    let marked = text.starts_with('\u{feff}');
    // Only the first one is the mark. Another one is text, and comes back with it.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // A file with both kinds keeps them, so that a change touches no other line.
    let windows = text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count();
    let text = if windows { text.replace("\r\n", "\n") } else { text.to_owned() };
    Ok(Text { text, windows, marked })
}

/// Only the text, for something that is never written.
pub fn read(path: &Path, name: &str) -> Result<String, String> {
    load(path, name).map(|file| file.text)
}

/// `text` the way the old file was written.
pub fn whole(text: &str, old: Option<&Text>) -> String {
    let mut whole = String::new();
    if old.is_some_and(|old| old.marked) {
        whole.push('\u{feff}');
    }
    match old.is_some_and(|old| old.windows) {
        true => whole.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n")),
        false => whole.push_str(text),
    }
    whole
}

/// The new file takes the old one's place in one step. `exists` says whether there is one.
pub fn put(path: &Path, bytes: &[u8], exists: bool) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    std::fs::create_dir_all(folder)?;
    let new = folder.join(format!(".anvillm-{}.tmp", crate::storage::new_id()));
    let saved = std::fs::write(&new, bytes)
        .and_then(|()| match exists {
            true => std::fs::set_permissions(&new, path.metadata()?.permissions()),
            false => Ok(()),
        })
        .and_then(|()| std::fs::rename(&new, path));
    if saved.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    saved
}
