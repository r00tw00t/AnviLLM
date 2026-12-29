//! Tables as Markdown.

/// A row can be this wide at most, whatever the file says about joined cells.
const MOST_CELLS: usize = 200;
/// A table can write this many characters into the text in all.
const MOST_WRITTEN: usize = 1_000_000;

#[derive(Default)]
pub struct Table {
    rows: Vec<Vec<String>>,
    cut: bool,
}

impl Table {
    pub fn row(&mut self) {
        self.rows.push(Vec::new());
    }

    /// `span` is how many columns the cell covers.
    pub fn cell(&mut self, paragraphs: &[String], span: usize) {
        let Some(row) = self.rows.last_mut() else { return };
        if row.len() >= MOST_CELLS {
            self.cut = true;
            return;
        }
        let text = paragraphs.iter().map(|text| text.trim()).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
        row.push(text);
        let more = span.clamp(1, MOST_CELLS) - 1;
        let room = MOST_CELLS.saturating_sub(row.len());
        self.cut |= more > room;
        row.extend(std::iter::repeat_n(String::new(), more.min(room)));
    }

    /// Lines of their own. A frame around text, which is a table with one column, is only its text.
    pub fn lines(self) -> (Vec<String>, bool) {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let filled = self.rows.into_iter().filter(|row| row.iter().any(|cell| !cell.is_empty()));
        let (mut lines, mut written, mut cut) = (Vec::new(), 0, self.cut);
        if columns < 2 {
            'rows: for row in filled {
                for cell in row.into_iter().filter(|cell| !cell.is_empty()) {
                    if !bounded(&mut lines, &mut written, cell, &mut cut) {
                        break 'rows;
                    }
                }
            }
            return (lines, cut);
        }
        for row in filled {
            let mut line = String::from("|");
            for at in 0..columns {
                let cell = row.get(at).map_or("", String::as_str);
                line.push_str(&format!(" {} |", cell.replace('|', "\\|").replace('\n', "<br>")));
            }
            if !bounded(&mut lines, &mut written, line, &mut cut) {
                break;
            }
            if lines.len() == 1 {
                let rule = format!("|{}", "---|".repeat(columns));
                if !bounded(&mut lines, &mut written, rule, &mut cut) {
                    break;
                }
            }
        }
        (lines, cut)
    }
}

/// Adds a line if it fits, or a UTF-8-safe prefix that does.
fn bounded(lines: &mut Vec<String>, written: &mut usize, text: String, cut: &mut bool) -> bool {
    let room = MOST_WRITTEN.saturating_sub(*written);
    if text.len() <= room {
        *written += text.len();
        lines.push(text);
        return true;
    }
    let mut end = room;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if end > 0 {
        *written += end;
        lines.push(text[..end].to_owned());
    }
    *cut = true;
    false
}
