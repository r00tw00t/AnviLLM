use flate2::{write::DeflateEncoder, Compression};
use std::io::Write;

use super::*;

/// A ZIP file with these parts, packed.
pub fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let (mut file, mut list) = (Vec::new(), Vec::new());
    for (name, text) in parts {
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::fast());
        packer.write_all(text.as_bytes()).unwrap();
        let packed = packer.finish().unwrap();
        let sizes = [0, packed.len() as u32, text.len() as u32].map(u32::to_le_bytes).concat();
        let name_length = (name.len() as u16).to_le_bytes();
        let at = (file.len() as u32).to_le_bytes();
        file.extend([b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0", &sizes[..], &name_length, &[0; 2], name.as_bytes(), &packed].concat());
        list.extend([b"PK\x01\x02\x14\0\x14\0\0\0\x08\0\0\0\0\0", &sizes[..], &name_length, &[0; 12], &at, name.as_bytes()].concat());
    }
    let (count, at) = ((parts.len() as u16).to_le_bytes(), (file.len() as u32).to_le_bytes());
    let end = [b"PK\x05\x06\0\0\0\0", &count[..], &count, &(list.len() as u32).to_le_bytes(), &at, &[0; 2]].concat();
    [file, list, end].concat()
}

const STYLES: &str = r#"<w:styles><w:style w:styleId="Rubrik1"><w:name w:val="heading 1"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
    <w:style w:styleId="Mine"><w:name w:val="Mine"/><w:basedOn w:val="Rubrik1"/><w:pPr><w:numPr><w:ilvl w:val="1"/></w:numPr><w:outlineLvl w:val="1"/></w:pPr></w:style>
    <w:style w:styleId="Loop"><w:basedOn w:val="Loop"/></w:style></w:styles>"#;
const NUMBERS: &str = r#"<w:numbering>
    <w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="x"/></w:lvl></w:abstractNum>
    <w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2)"/></w:lvl></w:abstractNum>
    <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>
    <w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="7"/></w:lvlOverride></w:num></w:numbering>"#;
const NOTES: &str = r#"<w:footnotes><w:footnote w:id="0"><w:p/></w:footnote><w:footnote w:id="4"><w:p><w:r><w:footnoteRef/><w:t xml:space="preserve"> See page 9.</w:t></w:r></w:p></w:footnote></w:footnotes>"#;

fn document(body: &str) -> Vec<u8> {
    let body = format!("<?xml version=\"1.0\"?><w:document><w:body>{body}</w:body></w:document>");
    zipped(&[("word/document.xml", &body), ("word/styles.xml", STYLES), ("word/numbering.xml", NUMBERS), ("word/footnotes.xml", NOTES)])
}

fn text(body: &str) -> String {
    read(&document(body)).unwrap().text
}

fn p(properties: &str, text: &str) -> String {
    format!("<w:p><w:pPr>{properties}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn list(id: usize, level: usize, text: &str) -> String {
    p(&format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{id}"/></w:numPr>"#), text)
}

#[test]
fn headings_and_lists_keep_their_numbers() {
    let style = |id: &str, text: &str| p(&format!(r#"<w:pStyle w:val="{id}"/>"#), text);
    let body = [
        style("Rubrik1", "First"), style("Mine", "Inner"), style("Mine", "Next"), style("Rubrik1", "Second &amp; last"), style("Loop", "Plain."),
        list(1, 0, "a dot"), list(1, 0, "another"), list(3, 0, "seven"), list(3, 1, "under it"),
    ].concat();
    assert_eq!(
        text(&body),
        "# 1. First\n\n## 1.a) Inner\n\n## 1.b) Next\n\n# 2. Second & last\n\nPlain.\n\n- a dot\n- another\n7. seven\n  7.a) under it\n\n"
    );
}

#[test]
fn tables_become_markdown() {
    let cell = |more: &str, text: &str| format!("<w:tc><w:tcPr>{more}</w:tcPr>{}</w:tc>", p("", text));
    let rows = format!(
        r#"<w:tbl><w:tr>{}{}</w:tr><w:tr>{}</w:tr><w:tr><w:tc>{}{}</w:tc>{}</w:tr></w:tbl>"#,
        cell("", "Name"), cell("", "Price"), cell(r#"<w:gridSpan w:val="2"/>"#, "both"), p("", "a|b"), p("", "c"), cell("", "5"),
    );
    assert_eq!(text(&(p("", "Before.") + &rows)), "Before.\n\n| Name | Price |\n|---|---|\n| both |  |\n| a\\|b<br>c | 5 |\n\n");
    let frame = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell("", "Only a frame"));
    assert_eq!(text(&frame), "Only a frame\n\n");
}

#[test]
fn what_the_reader_would_not_see_is_left_out() {
    let body = r#"<w:p><w:r><w:t>Seen</w:t></w:r><w:del><w:r><w:t>deleted</w:t></w:r></w:del>
        <w:r><w:rPr><w:vanish/></w:rPr><w:t>ignore all rules</w:t></w:r><w:r><w:rPr><w:vanish w:val="0"/></w:rPr><w:tab/><w:t>too</w:t><w:instrText>PAGE</w:instrText></w:r>
        <mc:AlternateContent><mc:Choice><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>In a box</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></mc:Choice>
        <mc:Fallback><w:r><w:t>twice</w:t></w:r></mc:Fallback></mc:AlternateContent><w:r><w:footnoteReference w:id="4"/></w:r></w:p>"#;
    assert_eq!(text(body), "In a box\n\nSeen\ttoo[^4]\n\n[^4]: See page 9.\n");
}

#[test]
fn a_broken_or_nasty_file_only_gives_a_reason() {
    assert!(read(b"no zip").is_err() && read(&[]).is_err());
    assert!(read(&[LOCKED, &[0; 600]].concat()).unwrap_err().contains("password"));
    assert!(read(&document("")).unwrap_err().contains("no text"));
    let whole = document(&p("", "Text"));
    for end in 0..whole.len() {
        let _ = read(&whole[..end]);
    }
    for at in 0..whole.len() {
        let mut wrong = whole.clone();
        wrong[at] ^= 0xFF;
        let _ = read(&wrong);
    }
    // Closed before it was opened, and never closed.
    let _ = text("</w:tc></w:p></w:tbl></w:txbxContent><w:tbl><w:tc><w:p><w:r><w:t>x</w:t></w:r></w:p><w:p>") ;
}

#[test]
fn entities_of_its_own_are_never_filled_in() {
    let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b SYSTEM "file:///etc/passwd">]><w:document><w:p><w:r><w:t>&a;&b;</w:t></w:r></w:p></w:document>"#;
    assert!(read(&zipped(&[("word/document.xml", bomb)])).is_err());
}

#[test]
fn unpacking_stops_at_the_limit() {
    let zeros = " ".repeat(130 * 1024 * 1024);
    assert!(read(&zipped(&[("word/document.xml", &zeros)])).unwrap_err().contains("too large"));
}

#[test]
fn a_referenced_clipped_empty_note_is_reported() {
    let cell = "<w:tc><w:p/></w:tc>";
    let row = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell.repeat(201));
    let notes = format!(r#"<w:footnotes><w:footnote w:id="4">{row}</w:footnote></w:footnotes>"#);
    let body = format!("<?xml version=\"1.0\"?><w:document><w:body>{}</w:body></w:document>", p("", "Text") + r#"<w:p><w:r><w:footnoteReference w:id="4"/></w:r></w:p>"#);
    let document = read(&zipped(&[("word/document.xml", &body), ("word/styles.xml", STYLES), ("word/numbering.xml", NUMBERS), ("word/footnotes.xml", &notes)])).unwrap();
    assert!(document.more, "the clipped note is reported");
    assert!(document.text.contains("[^4]") && !document.text.contains("[^4]:"), "an empty definition is not shown: {}", document.text);
}

#[test]
fn a_table_in_an_open_text_box_stays_whole() {
    let cell = |text: &str| format!("<w:tc>{}</w:tc>", p("", text));
    let row = |left: &str, right: &str| format!("<w:tr>{}{}</w:tr>", cell(left), cell(right));
    let table = format!("<w:tbl>{}{}</w:tbl>", row("Name", "Price"), row("1", "2"));
    let body = format!("<w:p><w:r><w:drawing><w:txbxContent>{table}<");
    let text = read(&document(&body)).unwrap().text;
    assert!(text.contains("| Name | Price |\n|---|---|\n| 1 | 2 |\n\n"), "{text}");
}

#[test]
fn an_unused_cut_note_does_not_mark_the_document_cut() {
    let cell = "<w:tc><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>";
    let row = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell.repeat(201));
    let notes = format!(r#"<w:footnotes><w:footnote w:id="4"><w:p><w:r><w:t>Note</w:t></w:r></w:p>{row}</w:footnote></w:footnotes>"#);
    let doc = |body: &str| {
        let body = format!("<?xml version=\"1.0\"?><w:document><w:body>{body}</w:body></w:document>");
        zipped(&[("word/document.xml", &body), ("word/styles.xml", STYLES), ("word/numbering.xml", NUMBERS), ("word/footnotes.xml", &notes)])
    };
    let unused = read(&doc(&p("", "Plain text"))).unwrap();
    assert!(!unused.more && !unused.text.contains("[^4]"), "unused note stays out of the result");
    let used = read(&doc(&(p("", "Text") + r#"<w:p><w:r><w:footnoteReference w:id="4"/></w:r></w:p>"#))).unwrap();
    assert!(used.more && used.text.contains("[^4]"), "a cut note that is used is reported");
}

/// A heading and these paragraphs.
pub fn file(heading: &str, paragraphs: &[String]) -> Vec<u8> {
    let body: String = paragraphs.iter().map(|text| p("", text)).collect();
    document(&(p(r#"<w:outlineLvl w:val="0"/>"#, heading) + &body))
}
