//! Finds the next tool call in a reply, skipping code blocks and quoted examples.

use super::super::behind_fence::call_behind;
use super::super::quoted::end_of_example;
use super::{ends_with_calls, read_call, starts_bare_call, OPEN};
use crate::fence::{unindented, Fence};

pub(super) fn find_open(text: &str, complete: bool, list: &mut Option<usize>) -> Option<(usize, bool)> {
    let mut at = 0;
    // The block of code that is open, where its text begins, and the list indent it lives under.
    let mut code: Option<(Fence, usize, usize)> = None;
    let mut paragraph = 0;
    while let Some(line) = text[at..].split_inclusive('\n').next() {
        let in_block = code.is_some();
        let trimmed = line.trim();
        let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
        if let Some((fence, _, base)) = &code {
            if let Some(found) = call_behind(fence, line, &text[at..], *base) {
                return Some((at + found, false));
            }
            if fence.closes(unindented(line, *base)) {
                code = None;
            }
        } else {
            if !trimmed.is_empty() && (*list).is_some_and(|base| spaces < base) {
                *list = None;
            }
            let relative = match *list {
                Some(base) if spaces >= base => &line[base..],
                _ => line,
            };
            let nested = (*list).filter(|&base| spaces >= base).and_then(|base| list_indent(relative).map(|indent| base + indent));
            if let Some((fence, _)) = Fence::opens(relative) {
                code = Some((fence, at + line.len(), (*list).unwrap_or(0)));
            } else if nested.is_none() && Fence::indented(line) {
                at += line.len();
                if trimmed.is_empty() {
                    paragraph = at;
                }
                continue;
            } else {
                if let Some(indent) = nested.or_else(|| list_indent(line)) {
                    *list = Some(indent);
                }
                if let Some(found) = line.find(OPEN) {
                    if let Some(end) = end_of_example(text, paragraph, at + found, complete) {
                        (at, paragraph) = (end, end);
                        continue;
                    }
                    // `<tool_call>` in backticks is only talk about calls.
                    if !line[..found].ends_with('`') {
                        return Some((at + found, false));
                    }
                } else if starts_bare_call(line) && ends_with_calls(&text[at..], complete) {
                    return Some((at, true));
                }
            }
        }
        at += line.len();
        if in_block || code.is_some() || line.trim().is_empty() {
            paragraph = at;
        }
    }
    // Models forget to end a block of code. Calls at the very end of the reply are still meant.
    let (_, from, _) = code.filter(|_| complete)?;
    let found = text[from..].match_indices(OPEN).map(|(at, _)| from + at);
    let mut found = found.filter(|&at| text[..at].ends_with('\n') && only_calls(&text[at..]));
    found.next().map(|at| (at, false))
}

/// Whole calls and nothing else.
fn only_calls(mut text: &str) -> bool {
    while let Some(body) = text.trim_start().strip_prefix(OPEN) {
        match read_call(body, false, true) {
            (Some(Ok(_)), end, _) => text = &body[end..],
            _ => return false,
        }
    }
    text.trim().is_empty()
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
