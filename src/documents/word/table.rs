//! Tables as Markdown.

/// A row can be this wide at most, whatever the file says about joined cells.
const MOST_CELLS: usize = 200;

#[derive(Default)]
pub struct Table {
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn row(&mut self) {
        self.rows.push(Vec::new());
    }

    /// `span` is how many columns the cell covers.
    pub fn cell(&mut self, paragraphs: &[String], span: usize) {
        let Some(row) = self.rows.last_mut() else { return };
        let text = paragraphs.iter().map(|text| text.trim()).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
        row.push(text);
        let more = span.clamp(1, MOST_CELLS) - 1;
        row.extend(std::iter::repeat_n(String::new(), more.min(MOST_CELLS.saturating_sub(row.len()))));
    }

    /// Lines of their own. A frame around text, which is a table with one column, is only its text.
    pub fn lines(self) -> Vec<String> {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let filled = self.rows.into_iter().filter(|row| row.iter().any(|cell| !cell.is_empty()));
        if columns < 2 {
            return filled.flatten().filter(|cell| !cell.is_empty()).collect();
        }
        let mut lines = Vec::new();
        for row in filled {
            let mut line = String::from("|");
            for at in 0..columns {
                let cell = row.get(at).map_or("", String::as_str);
                line.push_str(&format!(" {} |", cell.replace('|', "\\|").replace('\n', "<br>")));
            }
            lines.push(line);
            if lines.len() == 1 {
                lines.push(format!("|{}", "---|".repeat(columns)));
            }
        }
        lines
    }
}
