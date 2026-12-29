//! Puts letters together to words, lines and paragraphs, from where they stand.
//!
//! The order is that of the file, which is nearly always the order for reading, also with columns. Sorting by place
//! would mix the columns.

use super::matrix::Point;
use crate::documents::tidy::clean;

/// All of these in parts of the letters' size. A gap this wide is a space, and one this wide another column.
const SPACE: f64 = 0.17;
const COLUMN: f64 = 1.8;
/// Raised and lowered letters stay in their line.
const SAME_LINE: f64 = 0.5;
/// Letters may stand a little over each other.
const BACK: f64 = 0.6;
/// Lines further apart than this begin a new paragraph.
const PARAGRAPH: f64 = 1.75;
/// A line of the text may be at most this long, so the reading tools can reach all of it.
const LINE: usize = 1_000;

/// Some letters that are written in one go.
pub struct Piece<'a> {
    pub text: &'a str,
    pub start: Point,
    pub end: Point,
    /// Where the writing goes, one long.
    pub along: Point,
    pub size: f64,
}

struct Last {
    end: Point,
    along: Point,
    size: f64,
}

#[derive(Default)]
pub struct Lines {
    text: String,
    last: Option<Last>,
}

impl Lines {
    pub fn push(&mut self, piece: &Piece) {
        let blank = piece.text.trim().is_empty();
        if let Some(last) = self.last.take() {
            self.between(&last, piece);
        }
        match blank {
            true => self.space(),
            false => clean(piece.text, &mut self.text),
        }
        self.last = Some(Last { end: piece.end, along: piece.along, size: piece.size });
    }

    fn between(&mut self, last: &Last, piece: &Piece) {
        let step = (piece.start.0 - last.end.0, piece.start.1 - last.end.1);
        let (x, y) = last.along;
        let forward = step.0 * x + step.1 * y;
        // Below the line is positive.
        let down = step.0 * y - step.1 * x;
        let size = last.size.max(piece.size);
        let turned = piece.along.0 * x + piece.along.1 * y < 0.99;
        if turned || down.abs() > size * SAME_LINE || forward < -size * BACK {
            while self.text.ends_with(' ') {
                self.text.pop();
            }
            self.text.push('\n');
            // Upwards is the next column, or something beside the text.
            if turned || !(-size * SAME_LINE..size * PARAGRAPH).contains(&down) {
                self.text.push('\n');
            }
        } else if forward > size * COLUMN {
            self.space();
            self.text.push_str("  ");
        } else if forward > size * SPACE {
            self.space();
        }
    }

    fn space(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
            self.text.push(' ');
        }
    }

    /// A span with replacement text takes the place of all its letters.
    pub fn extend_end(&mut self, end: Point) {
        if let Some(last) = &mut self.last {
            last.end = end;
        }
    }

    /// The text of the page.
    pub fn end(self) -> String {
        let mut text = String::with_capacity(self.text.len());
        for line in self.text.trim().lines() {
            let line = line.trim_end();
            if line.is_empty() {
                if !text.ends_with("\n\n") {
                    text.push('\n');
                }
                continue;
            }
            let mut rest = line;
            while !rest.is_empty() {
                let end = rest.char_indices().nth(LINE).map_or(rest.len(), |(at, _)| at);
                let (piece, more) = rest.split_at(end);
                text.push_str(piece);
                text.push('\n');
                rest = more;
            }
        }
        text.truncate(text.trim_end().len());
        text
    }
}
