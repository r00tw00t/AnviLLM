//! PDF and Word files in a message. A short one goes along whole, like a text file. Of a long one the model gets
//! the beginning and hears how to read on, because all of it would fill the chat.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{File, MOST_LETTERS};
use crate::app::App;
use crate::context;
use crate::documents::{outline, read, tidy, Document, NEVER};
use crate::tools::lent;
use crate::transcript::Message;

/// What is not in the message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rest {
    /// Where the file was when the user added it.
    path: PathBuf,
    /// Lines in the message, and in the whole file.
    here: usize,
    lines: usize,
    /// The same for the pages of a PDF.
    pages: Option<(usize, usize)>,
    /// Of the whole file, guessed from its letters.
    tokens: usize,
    /// The file goes on, but the text of it could not be read.
    #[serde(default)]
    limited: bool,
}

impl File {
    pub(super) fn of_document(path: &Path, name: String) -> Result<Self, String> {
        let document = read(path, &NEVER)?;
        Ok(Self::first_part(path, name, document))
    }

    fn first_part(path: &Path, name: String, document: Document) -> Self {
        let mut text = document.text;
        let (lines, tokens) = (text.lines().count(), context::tokens(text.chars().count()));
        let most = text.char_indices().nth(MOST_LETTERS).map_or(text.len(), |(at, _)| at);
        let cut = tidy::cut(&mut text, most) || document.more;
        let rest = cut.then(|| Rest {
            path: path.to_owned(),
            here: text.lines().count(),
            lines,
            pages: document.pages.map(|pages| (text.lines().filter_map(outline::page_in).last().unwrap_or(1), pages)),
            tokens,
            limited: document.more,
        });
        Self { name, text, cut, rest, ..Self::default() }
    }

    /// For the user, when a long document was added.
    pub fn is_long(&self) -> Option<String> {
        let rest = self.rest.as_ref()?;
        let part = rest.pages.map_or("its first part".to_owned(), |(here, pages)| match here {
            1 => format!("page 1 of {pages}"),
            _ => format!("pages 1 to {here} of {pages}"),
        });
        let tokens = thousands(rest.tokens);
        let tail = if rest.limited { "only part of the file could be read" } else { "the model can read the rest" };
        Some(format!("{} has about {tokens} tokens. The message includes {part}, and {tail}", self.name))
    }
}

impl Rest {
    pub(super) fn label(&self) -> String {
        match self.pages {
            Some((1, pages)) => format!("page 1 of {pages}"),
            Some((here, pages)) => format!("pages 1 to {here} of {pages}"),
            None => "first part".to_owned(),
        }
    }

    pub(super) fn for_model(&self) -> String {
        let Self { here, lines, tokens, limited, .. } = self;
        let pages = self.pages.map_or(String::new(), |(here, pages)| format!(", up to page {here} of {pages}"));
        let path = lent::name(&self.path);
        let all = if *limited {
            format!("The text read so far has about {tokens} tokens, and the rest of the file could not be read.")
        } else {
            format!("All of it has about {tokens} tokens.")
        };
        let go_on = if here < lines {
            format!(
                " Read on only as far as you need: read_file with path {path} and offset {}. get_file_outline shows on which line each page or heading begins, and search_file finds words in it.",
                here + 1
            )
        } else {
            String::new()
        };
        format!("\n[This is only the beginning: lines 1 to {here} of {lines}{pages}. {all}{go_on}]")
    }
}

fn thousands(number: usize) -> String {
    match number {
        0..1000 => number.to_string(),
        _ => format!("{},{:03}", number / 1000, number % 1000),
    }
}

impl App {
    /// The tools may read the long documents of this chat, wherever they are, because the user added them.
    pub fn lend_documents(&self) {
        lent::lend(paths(&self.chats[self.current].messages));
    }
}

fn paths(messages: &[Message]) -> Vec<PathBuf> {
    let files = messages.iter().flat_map(|message| &message.files);
    files.filter_map(|file| Some(file.rest.as_ref()?.path.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(pages: Option<usize>) -> File {
        let text = (1..=100).map(|page| format!("{}\n\n{}\n", outline::page_mark(page, 100), "word ".repeat(200))).collect();
        File::first_part(Path::new("/x/A report.pdf"), "A report.pdf".to_owned(), Document { text, pages, more: false })
    }

    #[test]
    fn a_short_document_goes_along_whole() {
        let document = Document { text: "# Hi\n\nText\n".to_owned(), ..Document::default() };
        let file = File::first_part(Path::new("a.docx"), "a.docx".to_owned(), document);
        assert!(!file.cut && file.rest.is_none() && file.is_long().is_none());
        assert!(file.for_model().contains("<file name=\"a.docx\">\n# Hi\n\nText\n</file>"));
    }

    #[test]
    fn of_a_long_one_the_model_hears_how_to_read_on() {
        let file = long(Some(100));
        assert_eq!(file.label(), "A report.pdf · pages 1 to 24 of 100");
        assert!(file.is_long().unwrap().contains("25,"), "{:?}", file.is_long());
        let text = file.for_model();
        let lines = file.text.lines().count();
        assert!(text.contains(&format!("path added/A report.pdf and offset {}.", lines + 1)), "{text}");
        assert!(text.contains(&format!("lines 1 to {lines} of 300, up to page 24 of 100")) && text.ends_with("</file>"), "{text}");
        assert_eq!(long(None).label(), "A report.pdf · first part");
        let saved: File = serde_json::from_str(&serde_json::to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, file);
    }

    #[test]
    fn only_long_documents_of_the_chat_are_lent() {
        let mut message = Message::user("look");
        message.files = vec![long(None), File { name: "b.txt".into(), ..File::default() }];
        assert_eq!(paths(&[message]), [PathBuf::from("/x/A report.pdf")]);
    }
}
