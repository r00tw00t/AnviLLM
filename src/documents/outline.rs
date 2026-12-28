//! Where the parts of a document begin: the headings of a Word file, or the pages of a PDF.

/// Before each page of a PDF.
pub fn page_mark(page: usize, pages: usize) -> String {
    format!("--- Page {page} of {pages} ---")
}

/// The number of the page that begins with this line.
pub fn page_in(line: &str) -> Option<usize> {
    let (page, pages) = line.strip_prefix("--- Page ")?.strip_suffix(" ---")?.split_once(" of ")?;
    pages.parse::<usize>().ok()?;
    page.parse().ok()
}

/// The numbers of the lines, from 1, and what stands there. Pages are shown with their first line.
pub fn parts(text: &str) -> Vec<(usize, String)> {
    let mut parts: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (at, line) in text.lines().enumerate() {
        if let Some(page) = page_in(line) {
            parts.push((at + 1, format!("Page {page}")));
            open = true;
        } else if open && !line.trim().is_empty() {
            if let Some((_, page)) = parts.last_mut() {
                page.push_str(": ");
                page.push_str(line.trim());
            }
            open = false;
        } else if line.starts_with('#') && line.trim_start_matches('#').starts_with(' ') {
            parts.push((at + 1, line.to_owned()));
        }
    }
    parts
}
