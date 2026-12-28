//! PDF and Word files as plain text, for messages, tools and notes. Knows nothing about the window.
//!
//! Such a file can come from anyone, so it is never read in the window's own process: `apart.rs` starts this
//! program once more for each file. That one gets the open file and nothing else, may use little memory
//! and time, and gives back text. Whatever goes wrong there, the window goes on, and all its memory is free again.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

mod apart;
pub mod outline;
mod pdf;
#[cfg(test)]
mod tests;
pub mod tidy;
mod word;

pub use apart::done_if_asked;
#[cfg(test)]
pub use word::tests::file as a_word_file;

/// PDF files with many pictures are large, and only their text is unpacked.
const MOST_BYTES: u64 = 100 * 1024 * 1024;
/// Of text, about a million tokens. The text ends there.
const MOST_TEXT: usize = 4 * 1024 * 1024;

/// For callers that never stop.
pub static NEVER: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Pdf,
    Word,
    /// The format before 2007, which is only recognised.
    OldWord,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_string_lossy().to_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "docx" | "docm" => Some(Self::Word),
            "doc" => Some(Self::OldWord),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "word",
            Self::OldWord => "old-word",
        }
    }

    fn named(word: &str) -> Option<Self> {
        [Self::Pdf, Self::Word].into_iter().find(|kind| kind.word() == word)
    }
}

#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Document {
    /// Lines end with `\n`. A PDF has a line such as `--- Page 3 of 12 ---` before each page.
    pub text: String,
    /// Only a PDF knows its pages. In a Word file they depend on the printer.
    pub pages: Option<usize>,
    /// The file goes on after the text.
    pub more: bool,
}

/// The reason follows the name of the file, such as "it needs a password".
pub fn read(path: &Path, cancel: &AtomicBool) -> Result<Document, String> {
    let kind = Kind::of(path).ok_or("it is not a PDF or Word file")?;
    if kind == Kind::OldWord {
        return Err("it is in Word's old format. Open it in Word or LibreOffice and save it as .docx".to_owned());
    }
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let about = file.metadata().map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("it is not a normal file".to_owned());
    }
    if about.len() > MOST_BYTES {
        return Err(format!("it is larger than {} MB", MOST_BYTES / 1024 / 1024));
    }
    apart::read(kind, file, cancel)
}

/// Only in the process that is there for it, and in tests.
fn text_of(kind: Kind, bytes: Vec<u8>) -> Result<Document, String> {
    let mut document = match kind {
        Kind::Pdf => pdf::read(bytes)?,
        Kind::Word => word::read(&bytes)?,
        Kind::OldWord => return Err("it is in Word's old format".to_owned()),
    };
    if tidy::cut(&mut document.text, MOST_TEXT) {
        document.more = true;
    }
    Ok(document)
}
