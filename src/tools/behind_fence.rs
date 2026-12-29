//! Models write the closing fence of a block of code and a call right behind it, on one line:
//!
//! ````text
//! ```<tool_call>
//! ````
//!
//! Markdown doesn't end the block there, but the call is meant.

use super::parse::{read_call, FUNCTION, OPEN};
use crate::fence::{unindented, Fence};

/// Where the call begins on this line, when `fence` is open and ends right before it. `text` is
/// everything from the line on.
pub(super) fn call_behind(fence: &Fence, line: &str, text: &str, indent: usize) -> Option<usize> {
    let shifted = unindented(line, indent);
    let prefix = line.len() - shifted.len();
    let at = shifted.find(OPEN).filter(|&at| fence.closes(&shifted[..at]))?;
    let absolute = prefix + at;
    is_meant(fence, &text[absolute..], indent).then_some(absolute)
}

/// Not an example: the block doesn't go on to a closing fence after the calls.
fn is_meant(fence: &Fence, mut text: &str, indent: usize) -> bool {
    while let Some(body) = text.trim_start().strip_prefix(OPEN) {
        let start = body.trim_start();
        if !start.starts_with(FUNCTION) && !FUNCTION.starts_with(start) {
            return false;
        }
        let (call, end, _) = read_call(body, false, true);
        text = &body[end..];
        if call.is_none() {
            return true;
        }
    }
    !text.lines().any(|line| fence.closes(unindented(line, indent)))
}

#[cfg(test)]
mod tests {
    use crate::tools::parse;

    const READ: &str = "<tool_call>\n<function=read_file>\n<parameter=path>\na.rs\n</parameter>\n</function>\n</tool_call>";

    #[test]
    fn a_call_on_the_line_of_the_closing_fence_counts() {
        for (before, after) in [("```\ncode\n```", ""), ("````md\n```\n```` ", "\n"), ("~~~\ncode\n~~~", "\nNow I wait.")] {
            let reply = parse(&format!("So:\n{before}{READ}{after}"), true);
            assert_eq!(reply.calls.len(), 1, "{before}");
            assert!(reply.calls[0].is_ok());
            assert_eq!(reply.text.trim_end(), format!("So:\n{}{}", before.trim_end(), if after.trim().is_empty() { "" } else { "\n\nNow I wait." }));
        }
        assert_eq!(parse(&format!("```\ncode\n```{READ}\n{READ}"), true).calls.len(), 2);
        // The text of a file has blocks of its own.
        let write = READ.replace("read_file", "write_file").replace("</function>", "<parameter=content>\n```\nx\n```\n</parameter>\n</function>");
        assert_eq!(parse(&format!("```\ncode\n```{write}"), true).calls.len(), 1);
    }

    #[test]
    fn a_call_inside_a_block_stays_text() {
        for quoted in [
            format!("```\n{READ}\n```"),
            format!("```{READ}\n```"),
            format!("````\n```{READ}\n````"),
            format!("~~~\n```{READ}\n~~~"),
            format!("```\ncode\n```{READ}\n```"),
            format!("```\ncode\n```{READ}\n{READ}\n```\nThat is how it looks."),
            format!("```\ncode```{READ}\n```"),
            "```\ncode\n```<tool_call> is the start.\n```".to_owned(),
        ] {
            let reply = parse(&quoted, true);
            assert!(reply.calls.is_empty(), "{quoted}");
            assert_eq!(reply.text, quoted);
        }
    }

    #[test]
    fn a_list_relative_fence_stays_text() {
        let example = "- Example:\n\n    ~~~xml\n  <tool_call><function=run_command><parameter=argv>[\"echo\",\"example\"]</parameter></function></tool_call>\n    ~~~\n";
        let reply = parse(&format!("{example}\n{READ}"), true);
        assert_eq!(reply.calls.len(), 1, "the real call after the example counts");
        assert!(reply.calls[0].is_ok());
        assert_eq!(reply.text.trim_end(), example.trim_end());
    }

    #[test]
    fn an_unindented_line_inside_a_fence_keeps_the_list_context() {
        let example = "- Example:\n\n    ~~~\nx\n    ~~~\n\n    ~~~xml\n  <tool_call><function=run_command><parameter=argv>[\"echo\",\"example\"]</parameter></function></tool_call>\n    ~~~\n";
        let reply = parse(example, true);
        assert!(reply.calls.is_empty(), "the call inside the second fence stays text");
        assert_eq!(reply.text, example);
    }

    #[test]
    fn a_nested_list_marker_keeps_its_own_indent() {
        let example = "- Example:\n    - Nested:\n\n        ~~~xml\n  <tool_call><function=run_command><parameter=argv>[\"echo\",\"example\"]</parameter></function></tool_call>\n        ~~~\n";
        let reply = parse(example, true);
        assert!(reply.calls.is_empty(), "the nested list example stays text");
        assert_eq!(reply.text, example);
    }

    #[test]
    fn a_list_context_survives_a_previous_call() {
        let text = "- Example:\n  <tool_call><function=read_file><parameter=path>a.rs</parameter></function></tool_call>\n\n    ~~~xml\n  <tool_call><function=run_command><parameter=argv>[\"echo\",\"example\"]</parameter></function></tool_call>\n    ~~~\n";
        let reply = parse(text, true);
        assert_eq!(reply.calls.len(), 1, "only the real read_file call counts");
        assert!(reply.calls[0].is_ok());
        assert!(reply.text.contains("~~~xml") && reply.text.contains("[\"echo\",\"example\"]"), "the example stays text: {}", reply.text);
    }

    #[test]
    fn it_never_shows_as_text_while_it_is_written() {
        let source = format!("```\ncode\n```{READ}");
        for (end, _) in source.char_indices() {
            let reply = parse(&source[..end], false);
            assert!(!reply.text.contains('<'), "{:?}", reply.text);
        }
    }
}
