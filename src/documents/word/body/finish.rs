use super::*;

impl Body<'_> {
    pub(super) fn close(&mut self, name: &str) {
        match name {
            "p" => self.end_paragraph(),
            "r" => (self.in_run, self.hidden) = (false, false),
            "t" => self.in_text = false,
            "tc" if self.frames.len() > 1 => {
                self.pop_open('f');
                let Some(frame) = self.frames.pop() else { return };
                let texts: Vec<_> = frame.paragraphs.into_iter().map(|(_, _, text)| text).collect();
                self.tables.last_mut().into_iter().for_each(|table| table.cell(&texts, frame.span));
            }
            "txbxContent" if self.frames.len() > 1 => {
                self.pop_open('f');
                let inside = self.frames.pop().map(|frame| frame.paragraphs).unwrap_or_default();
                self.frame().paragraphs.extend(inside);
                if let Some((run, hidden)) = self.runs.pop() {
                    (self.in_run, self.hidden) = (run, hidden);
                }
            }
            "tbl" => {
                self.pop_open('t');
                let (lines, cut) = self.tables.pop().map(Table::lines).unwrap_or_default();
                self.full |= cut;
                let rows = lines.into_iter().enumerate().map(|(at, line)| (String::new(), at > 0, line));
                self.frame().paragraphs.extend(rows);
            }
            _ => {}
        }
    }

    fn pop_open(&mut self, kind: char) {
        if self.open.last() == Some(&kind) {
            self.open.pop();
        }
    }

    /// Ends the open containers at an abrupt stop, so the text read so far is kept.
    pub(super) fn finish(&mut self) {
        loop {
            let depth = self.frames.len().saturating_sub(1);
            while self.paragraphs.last().is_some_and(|paragraph| paragraph.frame == depth) {
                self.end_paragraph();
            }
            let Some(kind) = self.open.pop() else { break };
            match kind {
                't' => {
                    let (lines, cut) = self.tables.pop().map(Table::lines).unwrap_or_default();
                    self.full |= cut;
                    let rows = lines.into_iter().enumerate().map(|(at, line)| (String::new(), at > 0, line));
                    self.frame().paragraphs.extend(rows);
                }
                'f' => {
                    let Some(frame) = self.frames.pop() else { continue };
                    match (frame.cell, self.tables.last_mut()) {
                        (true, Some(table)) => {
                            let texts: Vec<_> = frame.paragraphs.into_iter().map(|(_, _, text)| text).collect();
                            table.cell(&texts, frame.span);
                        }
                        _ => self.frame().paragraphs.extend(frame.paragraphs),
                    }
                }
                _ => {}
            }
        }
    }
}
