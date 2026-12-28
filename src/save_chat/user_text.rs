//! What the user wrote, as Markdown. The window shows it letter by letter, so the file should too:
//! lines stay lines, and a "# " or a "<tag>" is not taken for a heading or for HTML. Blocks of code
//! are left alone.

use crate::fence::Fence;

pub fn as_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut open: Option<Fence> = None;
    let mut lines = text.trim_end().lines().peekable();
    while let Some(line) = lines.next() {
        match &open {
            Some(fence) => {
                out.push_str(line);
                if fence.closes(line) {
                    open = None;
                }
            }
            None => {
                open = Fence::opens(line).map(|(fence, _)| fence);
                match open {
                    Some(_) => out.push_str(line),
                    None => out.push_str(&plain(line)),
                }
                // Two spaces keep the next line on a line of its own.
                let goes_on = lines.peek().is_some_and(|next| !next.trim().is_empty() && Fence::opens(next).is_none());
                if open.is_none() && goes_on && !line.trim().is_empty() {
                    out.push_str("  ");
                }
            }
        }
        out.push('\n');
    }
    out.truncate(out.trim_end_matches('\n').len());
    out
}

/// One line that is not code.
pub fn plain(line: &str) -> String {
    let start = line.trim_start();
    let underline = |sign: char| !start.is_empty() && start.trim_end().chars().all(|letter| letter == sign);
    let mut out = line[..line.len() - start.len()].to_owned();
    if start.starts_with('#') || underline('-') || underline('=') {
        out.push('\\');
    }
    // Every second piece is between backticks.
    for (at, piece) in start.split('`').enumerate() {
        if at > 0 {
            out.push('`');
        }
        let mut letters = piece.chars().peekable();
        while let Some(letter) = letters.next() {
            let tag = letters.peek().is_some_and(|next| next.is_ascii_alphabetic() || "/!?".contains(*next));
            if letter == '<' && tag && at % 2 == 0 {
                out.push('\\');
            }
            out.push(letter);
        }
    }
    out
}
