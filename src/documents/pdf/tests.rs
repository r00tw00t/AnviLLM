//! With small PDF files that are put together here.

use super::*;

/// One page for each text of drawing commands. `extra` goes into the page, `objects` start with number 10.
pub fn file(pages: &[&str], extra: &str, objects: &[&str]) -> Vec<u8> {
    let font = "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>";
    let kids: String = (0..pages.len()).map(|at| format!("{} 0 R ", 100 + at * 2)).collect();
    let mut all = vec![
        (1, "<</Type/Catalog/Pages 2 0 R>>".to_owned()),
        (2, format!("<</Type/Pages/Count {}/Kids[{kids}]>>", pages.len())),
        (3, font.to_owned()),
    ];
    all.extend(objects.iter().enumerate().map(|(at, object)| (10 + at, (*object).to_owned())));
    for (at, page) in pages.iter().enumerate() {
        let own = 100 + at * 2;
        let resources = if extra.contains("/Resources") { "" } else { "/Resources<</Font<</F 3 0 R>>>>" };
        all.push((own, format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Contents {} 0 R{resources}{extra}>>", own + 1)));
        all.push((own + 1, format!("<</Length {}>>stream\n{page}\nendstream", page.len())));
    }
    let (mut text, mut table) = ("%PDF-1.7\n".to_owned(), String::new());
    for (number, object) in &all {
        table.push_str(&format!("{number} 1\n{:010} 00000 n \n", text.len()));
        text.push_str(&format!("{number} 0 obj\n{object}\nendobj\n"));
    }
    let start = text.len();
    text.push_str(&format!("xref\n0 1\n0000000000 65535 f \n{table}trailer\n<</Size 1000/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n"));
    text.into_bytes()
}

fn one(page: &str) -> String {
    let document = read(file(&[page], "", &[])).unwrap();
    document.text.strip_prefix("--- Page 1 of 1 ---\n\n").unwrap().trim_end().to_owned()
}

#[test]
fn pages_have_their_marks() {
    let hello = "BT /F 12 Tf 50 700 Td (Hello \\(you\\), 5 \\200) Tj 0 -14 Td (second line) Tj ET";
    let document = read(file(&[hello, "0 0 10 10 re f", "BT /F 12 Tf 50 700 Td (End) Tj ET"], "", &[])).unwrap();
    assert_eq!((document.pages, document.more), (Some(3), false));
    let whole = "--- Page 1 of 3 ---\n\nHello (you), 5 €\nsecond line\n\n--- Page 2 of 3 ---\n\n(no text on this page)\n\n--- Page 3 of 3 ---\n\nEnd";
    assert_eq!(document.text.trim_end(), whole);
}

#[test]
fn words_are_found_by_their_places() {
    assert_eq!(one("BT /F 12 Tf 50 700 Td [(He) 20 (llo) -400 (wor) 10 (ld)] TJ ET"), "Hello world");
    assert_eq!(one("BT /F 12 Tf 50 700 Td (one) Tj 60 0 Td (two) Tj ET").split_whitespace().collect::<Vec<_>>(), ["one", "two"]);
    let far = one("BT /F 12 Tf 50 700 Td (first) Tj 0 -60 Td (after a gap) Tj ET");
    assert_eq!(far, "first\n\nafter a gap");
}

#[test]
fn a_form_field_and_a_drawing_in_a_drawing_are_read() {
    let field = "<</Type/Annot/Subtype/Widget/FT/Tx/V(Ada)/Rect[100 698 300 720]/AP<</N 11 0 R>>>>";
    let typed = "BT /F 12 Tf 2 2 Td (Ada Lovelace) Tj ET";
    let looks = format!("<</Subtype/Form/BBox[0 0 200 22]/Resources<</Font<</F 3 0 R>>>>/Length {}>>stream\n{typed}\nendstream", typed.len());
    let text = read(file(&["BT /F 12 Tf 50 700 Td (Name) Tj ET"], "/Annots[10 0 R]", &[field, &looks])).unwrap().text;
    assert!(text.contains("Name") && text.contains("Ada Lovelace"), "{text}");
    let drawn = "BT /F 12 Tf 50 700 Td (inside) Tj ET /X Do";
    // It draws itself, without end.
    let form = format!("<</Type/XObject/Subtype/Form/BBox[0 0 600 800]/Resources<</Font<</F 3 0 R>>/XObject<</X 10 0 R>>>>/Length {}>>stream\n{drawn}\nendstream", drawn.len());
    let text = read(file(&["/X Do"], "/Resources<</XObject<</X 10 0 R>>>>", &[&form])).unwrap().text;
    assert!(text.contains("inside"), "{text}");
}

#[test]
fn a_timeout_without_text_is_named() {
    assert!(no_text(false, true).contains("took too long"));
    assert!(no_text(true, false).contains("too deeply nested"));
    assert!(no_text(false, false).contains("only pictures of pages"));
}

#[test]
fn a_file_without_readable_text_says_why() {
    let scanned = read(file(&["0 0 600 800 re f"], "", &[])).unwrap_err();
    assert!(scanned.contains("only pictures of pages"), "{scanned}");
    let forms: Vec<String> = (0..10).map(|at| {
        let (child, stream) = if at == 9 { (String::new(), "") } else { (format!("/Resources<</XObject<</X {} 0 R>>>>", 11 + at), "/X Do") };
        format!("<</Type/XObject/Subtype/Form/BBox[0 0 600 800]{child}/Length {}>>stream\n{stream}\nendstream", stream.len())
    }).collect::<Vec<_>>();
    let refs: Vec<&str> = forms.iter().map(String::as_str).collect();
    let deep = read(file(&["/X Do"], "/Resources<</XObject<</X 10 0 R>>>>", &refs)).unwrap_err();
    assert!(deep.contains("too deeply nested"), "{deep}");
    let nameless = "<</Type/Font/Subtype/Type0/BaseFont/X/Encoding/Identity-H/DescendantFonts[<</Type/Font/Subtype/CIDFontType2/BaseFont/X/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>>>]>>";
    let unknown = read(file(&["BT /F 12 Tf 50 700 Td <000100020003> Tj ET"], "/Resources<</Font<</F 10 0 R>>>>", &[nameless])).unwrap_err();
    assert!(unknown.contains("fonts don't say"), "{unknown}");
    assert!(read(b"no pdf at all".to_vec()).is_err() && read(Vec::new()).is_err());
}

/// Whatever is broken, it ends, and without a panic.
#[test]
fn a_broken_file_does_no_harm() {
    let whole = file(&["q 1 0 0 1 5 5 cm BT /F 12 Tf 50 700 Td [(He) 20 (llo)] TJ T* (x) ' ET Q"], "/Annots[10 0 R]", &["<</Subtype/FreeText/Contents(note)>>"]);
    for end in (0..whole.len()).step_by(7) {
        let _ = read(whole[..end].to_vec());
    }
    for at in 0..whole.len() {
        let mut bytes = whole.clone();
        bytes[at] = bytes[at].wrapping_mul(31).wrapping_add(17);
        let _ = read(bytes);
    }
}
