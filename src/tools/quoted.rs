//! Calls that a reply only shows as an example, in backticks inside a sentence. They never run.
//!
//! One backtick somewhere before a call is not enough, because a real call would be lost then. It
//! counts as an example when backticks also end it: right behind the tag, or behind the whole call.

use super::parse::{read_call, FUNCTION, OPEN};

/// Where the example ends whose `<tool_call>` is at `at`, or `None` when it is a call. `paragraph`
/// is where the text around it begins, because backticks don't reach over an empty line.
pub(super) fn end_of_example(text: &str, paragraph: usize, at: usize, complete: bool) -> Option<usize> {
    let open = left_open(&text[paragraph..at]);
    if open.is_empty() {
        return None;
    }
    let from = at + OPEN.len();
    let line = text[from..].lines().next().unwrap_or_default();
    // Only the tag, in talk about calls.
    let tag = &line[..line.find(FUNCTION).unwrap_or(line.len())];
    if let Some(end) = closed(tag, &open) {
        return Some(from + end);
    }
    let mut rest = &text[at..];
    while let Some(body) = rest.trim_start().strip_prefix(OPEN) {
        let (call, end, _) = read_call(body, false, true);
        if call.is_none() {
            // Until its end is there, it can be either.
            return (!complete).then_some(text.len());
        }
        rest = &body[end..];
    }
    // On the line where the calls end, or first on the next one.
    let behind = rest.trim_start();
    let between = rest[..rest.len() - behind.len()].matches('\n').count();
    let line = behind.lines().next().unwrap_or_default();
    if between < 2 {
        if let Some(end) = closed(line, &open).filter(|_| between == 0 || line.starts_with('`')) {
            return Some(text.len() - behind.len() + end);
        }
    }
    let unclear = OPEN.starts_with(behind) || (between == 0 && !behind.contains('\n'));
    (!complete && unclear).then_some(text.len())
}

/// Every group of backticks: where it begins, and how long it is.
fn groups(text: &str) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    for (at, _) in text.match_indices('`') {
        match all.last_mut() {
            Some((from, length)) if *from + *length == at => *length += 1,
            _ => all.push((at, 1)),
        }
    }
    all
}

/// Lengths of the groups that no other one of the same length has closed.
fn left_open(text: &str) -> Vec<usize> {
    let all = groups(text);
    let (mut open, mut at) = (Vec::new(), 0);
    while let Some(&(_, length)) = all.get(at) {
        match all[at + 1..].iter().position(|&(_, other)| other == length) {
            Some(more) => at += more + 1,
            None => open.push(length),
        }
        at += 1;
    }
    open
}

/// Behind the first group that closes one of these.
fn closed(line: &str, open: &[usize]) -> Option<usize> {
    groups(line).into_iter().find(|(_, length)| open.contains(length)).map(|(at, length)| at + length)
}

#[cfg(test)]
mod tests {
    use crate::tools::parse;

    const EDIT: &str = "<tool_call>\n<function=write_file>\n<parameter=path>\na.md\n</parameter>\n<parameter=content>\nUse `x` and\n```\ncode\n```\n</parameter>\n</function>\n</tool_call>";

    #[test]
    fn a_quoted_call_never_runs() {
        let one_line = EDIT.replace('\n', "");
        for quoted in [
            format!("Like `{EDIT}`"),
            format!("Like ` {EDIT} ` here."),
            format!("Like `\n{EDIT}\n`"),
            format!("Like `\n    example\n{EDIT}\n`"),
            format!("Like `so: {EDIT}\n{EDIT}`."),
            format!("I use `x`, then `call: {EDIT}`"),
            format!("``` {one_line}```"),
            format!("`` {one_line} `` is it."),
            "Write ` <tool_call> ` first, then <function=read_file>.".to_owned(),
            format!("It`s `` {EDIT} ``"),
        ] {
            let reply = parse(&quoted, true);
            assert!(reply.calls.is_empty(), "{quoted}");
            assert_eq!(reply.text, quoted);
            for (end, _) in quoted.char_indices() {
                assert!(parse(&quoted[..end], false).calls.is_empty(), "{}", &quoted[..end]);
            }
        }
    }

    #[test]
    fn a_real_call_still_runs() {
        for before in [
            "", "I change `a.md`:\n", "I change `a.md`: ", "It`s time.\n", "It`s time: ", "`<tool_call>` comes now: ",
            "Like ` <tool_call> `.\n", "```ls``` ran. ", "One ` here.\n\n", "Two ``s, one ` and \n",
        ] {
            for after in ["", "\n", "\nThen I look at `b.md`.", "\n\n`b.md` is next."] {
                let source = format!("{before}{EDIT}{after}");
                let reply = parse(&source, true);
                assert_eq!(reply.calls.len(), 1, "{source}");
                assert!(reply.calls[0].as_ref().unwrap().get("content").unwrap().ends_with("```"));
            }
        }
    }

    #[test]
    fn a_block_before_or_after_a_call_is_no_example() {
        let source = format!("```\ncode\n```\n{EDIT}\n```\nmore\n```");
        assert_eq!(parse(&source, true).calls.len(), 1);
    }

    /// Both can be in one reply.
    #[test]
    fn a_call_after_an_example_counts() {
        let reply = parse(&format!("Like ` {EDIT} `.\n\n{EDIT}"), true);
        assert_eq!((reply.calls.len(), reply.text.as_str()), (1, format!("Like ` {EDIT} `.").as_str()));
    }
}
