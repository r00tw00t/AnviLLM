//! Small Markdown reader for chat replies. It accepts unfinished text, because replies are
//! parsed again on every streamed token.

mod highlight;
mod table;
mod words;

use std::ops::Range;

use self::highlight::highlight;
pub use self::table::{Align, Cell};
use self::words::inline;
use crate::formulas;

/// Text style of a span. The low bits are flags, the rest is a syntax colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style(pub u8);

impl Style {
    pub const BOLD: u8 = 1;
    pub const ITALIC: u8 = 2;
    pub const CODE: u8 = 4;
    pub const KEYWORD: u8 = 8;
    pub const STRING: u8 = 16;
    pub const COMMENT: u8 = 32;
    pub const NUMBER: u8 = 64;

    pub fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Paragraph,
    Heading,
    /// List item with its marker text ("•" or "2.").
    Item(String),
    /// Lines after ">".
    Quote,
    /// Code with its language label.
    Code(String),
    /// One cell of a table. The cells of a table follow each other, row by row.
    Cell(Cell),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Parsed {
    pub kind: Kind,
    pub text: String,
    pub spans: Vec<(Range<usize>, Style)>,
}

/// `writing` is true while more of the text may come.
pub fn parse(source: &str, writing: bool) -> Vec<Parsed> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut list: Option<usize> = None;
    let mut lines = source.lines();
    let flush = |paragraph: &mut String, blocks: &mut Vec<Parsed>, writing: bool| {
        if !paragraph.is_empty() {
            blocks.push(inline(Kind::Paragraph, paragraph, writing));
            paragraph.clear();
        }
    };
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
        if !trimmed.is_empty() && list.is_some_and(|base| spaces < base) {
            list = None;
        }
        let without_list = match list {
            Some(base) if spaces >= base => &line[base..],
            _ => line,
        };
        let last = writing && lines.clone().next().is_none();
        if let Some((fence, language)) = crate::fence::Fence::opens(without_list) {
            flush(&mut paragraph, &mut blocks, false);
            let mut code = String::new();
            for line in lines.by_ref() {
                let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
                let without_list = match list {
                    Some(base) if spaces >= base => &line[base..],
                    _ => line,
                };
                if fence.closes(without_list) {
                    break;
                }
                if !code.is_empty() {
                    code.push('\n');
                }
                code.push_str(line);
            }
            let spans = highlight(&code);
            blocks.push(Parsed { kind: Kind::Code(language.to_owned()), text: code, spans });
        } else if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks, false);
        } else if let Some(cells) = table::read(trimmed, &mut lines, writing) {
            flush(&mut paragraph, &mut blocks, false);
            blocks.extend(cells);
        } else if let Some(text) = heading(trimmed) {
            flush(&mut paragraph, &mut blocks, false);
            blocks.push(inline(Kind::Heading, text, last));
        } else if let Some((marker, text)) = list_item(trimmed) {
            flush(&mut paragraph, &mut blocks, false);
            list = list_indent(line);
            blocks.push(inline(Kind::Item(marker), text, last));
        } else if quoted(trimmed).is_some() {
            flush(&mut paragraph, &mut blocks, false);
            let mut quote = String::new();
            let mut next = quoted(trimmed);
            while let Some(line) = next {
                let item = list_item(line);
                match (&item, line) {
                    (_, "") => quote.push_str("\n\n"),
                    (Some((marker, text)), _) => quote = format!("{}\n{marker} {text}", quote.trim_end()),
                    _ if quote.is_empty() || quote.ends_with('\n') => quote.push_str(line),
                    _ => quote = quote + " " + line,
                }
                next = lines.clone().next().and_then(|line| quoted(line.trim()));
                if next.is_some() {
                    lines.next();
                }
            }
            let last = writing && lines.clone().next().is_none();
            blocks.push(inline(Kind::Quote, quote.trim(), last));
        } else if formulas::starts_block(trimmed) {
            flush(&mut paragraph, &mut blocks, false);
            let mut formula = trimmed.to_owned();
            let mut open = !formulas::is_closed(&formula);
            while let Some(line) = lines.clone().next().filter(|line| open && !line.trim().is_empty()) {
                formula = formula + "\n" + line.trim();
                open = !formulas::is_closed(&formula);
                lines.next();
            }
            let last = writing && lines.clone().next().is_none();
            blocks.push(inline(Kind::Paragraph, &formula, last));
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(trimmed);
        }
    }
    flush(&mut paragraph, &mut blocks, writing);
    // One that only holds the start of a formula.
    blocks.retain(|block| !matches!(block.kind, Kind::Paragraph | Kind::Quote) || !block.text.is_empty());
    blocks
}

fn heading(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    (text.len() < line.len()).then(|| text.strip_prefix(' '))?
}

fn quoted(line: &str) -> Option<&str> {
    let text = line.strip_prefix('>')?;
    (text.is_empty() || text.starts_with(' ')).then(|| text.trim())
}

fn list_item(line: &str) -> Option<(String, &str)> {
    if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(("•".to_owned(), text.trim_start()));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let text = line[digits..].strip_prefix(". ")?;
    (digits > 0).then(|| (line[..=digits].to_owned(), text.trim_start()))
}

fn list_indent(line: &str) -> Option<usize> {
    let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
    let trimmed = line.trim();
    let width = if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
        1
    } else {
        let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !trimmed[digits..].starts_with(". ") {
            return None;
        }
        digits + 1
    };
    let after = &trimmed[width + 1..];
    let extra = after.len() - after.trim_start_matches(' ').len();
    Some(spaces + width + 1 + extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blocks_and_inline_styles() {
        let blocks = parse("# Title\n\nSome **bold** and `code`.\n- one\n2. two\n```rust\nlet x = 1;\n```\nend", false);
        let kinds: Vec<_> = blocks.iter().map(|block| block.kind.clone()).collect();
        assert_eq!(
            kinds,
            [
                Kind::Heading,
                Kind::Paragraph,
                Kind::Item("•".into()),
                Kind::Item("2.".into()),
                Kind::Code("rust".into()),
                Kind::Paragraph,
            ]
        );
        assert_eq!(blocks[1].text, "Some bold and code.");
        assert_eq!(blocks[1].spans, [(5..9, Style(Style::BOLD)), (14..18, Style(Style::CODE))]);
    }

    #[test]
    fn code_in_a_line_and_longer_fences_end_where_they_should() {
        let kinds = |source: &str| parse(source, false).into_iter().map(|block| (block.kind, block.text)).collect::<Vec<_>>();
        let inside = kinds("```ls -la```\n\nAfter");
        assert_eq!(inside, [(Kind::Paragraph, "ls -la".to_owned()), (Kind::Paragraph, "After".to_owned())]);
        let longer = kinds("````md\n```\na\n```\n````\nAfter");
        assert_eq!(longer, [(Kind::Code("md".to_owned()), "```\na\n```".to_owned()), (Kind::Paragraph, "After".to_owned())]);
    }

    #[test]
    fn quotes_are_one_block() {
        let blocks = parse("He said:\n> To be **or**\n> not.\n>\n> - one\n> 2. two\nOk, 3 > 2.", false);
        let texts: Vec<_> = blocks.iter().map(|block| (block.kind.clone(), block.text.as_str())).collect();
        let quote = "To be or not.\n• one\n2. two";
        assert_eq!(texts, [(Kind::Paragraph, "He said:"), (Kind::Quote, quote), (Kind::Paragraph, "Ok, 3 > 2.")]);
        assert!(parse(">", true).is_empty());
    }

    #[test]
    fn a_fence_in_a_list_item_stays_code() {
        let source = "- Example:\n\n    ~~~sh\n    echo one\n    echo two\n    ~~~\nAfter";
        let blocks = parse(source, false);
        let kinds: Vec<_> = blocks.iter().map(|block| (block.kind.clone(), block.text.as_str())).collect();
        assert_eq!(kinds, [
            (Kind::Item("•".into()), "Example:"),
            (Kind::Code("sh".into()), "    echo one\n    echo two"),
            (Kind::Paragraph, "After"),
        ]);
        let plain = parse("    ```sh\n    echo\n", false);
        assert!(plain.iter().all(|block| !matches!(block.kind, Kind::Code(_))), "a top-level fence stays indented code");
    }

    #[test]
    fn signs_that_style_nothing_stay() {
        let shown = |source: &str| parse(source, false).remove(0).text;
        for same in [
            "5*3 = 15, och 4*2 = 8, 7*7 = 49", "Radera alla *.tmp och *.log", "def f(*args, **kwargs):", "Ett ` tecken",
            "2 * 3 * 4", "2**3 och 4**2", "a ** b", "slut**", "*", "**", "f(**a, **b)", "å*b*",
        ] {
            assert_eq!(shown(same), same);
        }
        for (source, text) in [
            ("**fet** och *kursiv*, `a*b`", "fet och kursiv, a*b"),
            ("***båda***", "båda"),
            ("**a *b***", "a b"),
            ("*a **b** c*", "a b c"),
            ("(*a*) **`x*`** y*", "(a) x* y*"),
            ("``a`b`` och `*`", "a`b och *"),
            ("中文**粗体**中文", "中文粗体中文"),
        ] {
            assert_eq!(shown(source), text);
        }
        let blocks = parse("*a **b** c*", false);
        let both = Style(Style::BOLD | Style::ITALIC);
        assert_eq!(blocks[0].spans, [(0..2, Style(Style::ITALIC)), (2..3, both), (3..5, Style(Style::ITALIC))]);
        // The end may still come.
        assert_eq!(parse("Some **bo", true)[0].text, "Some bo");
        assert_eq!(parse("5*3 = 1", true)[0].text, "5*3 = 1");
    }

    /// Streaming cuts the text anywhere, so every prefix must parse with valid spans.
    #[test]
    fn every_prefix_parses() {
        let source = "Hej **värld** *å* `x→y`\n1. a\n```rust\nlet s = \"å\\\"\\\\ö\"; // hé\nlet n = 1_000;\n```\n## Slut";
        for (end, _) in source.char_indices() {
            for block in parse(&source[..end], true) {
                for (range, _) in block.spans {
                    assert!(block.text.get(range).is_some());
                }
            }
        }
    }
}
