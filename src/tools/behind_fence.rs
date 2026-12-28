//! Models write the closing fence of a block of code and a call right behind it, on one line:
//!
//! ````text
//! ```<tool_call>
//! ````
//!
//! Markdown doesn't end the block there, but the call is meant.

use super::parse::{read_call, FUNCTION, OPEN};
use crate::fence::Fence;

/// Where the call begins on this line, when `fence` is open and ends right before it. `text` is
/// everything from the line on.
pub(super) fn call_behind(fence: &Fence, line: &str, text: &str) -> Option<usize> {
    let at = line.find(OPEN).filter(|&at| fence.closes(&line[..at]))?;
    is_meant(fence, &text[at..]).then_some(at)
}

/// Not an example: the block doesn't go on to a closing fence after the calls.
fn is_meant(fence: &Fence, mut text: &str) -> bool {
    while let Some(body) = text.trim_start().strip_prefix(OPEN) {
        let start = body.trim_start();
        if !start.starts_with(FUNCTION) && !FUNCTION.starts_with(start) {
            return false;
        }
        let (call, end) = read_call(body, false);
        text = &body[end..];
        if call.is_none() {
            return true;
        }
    }
    !text.lines().any(|line| fence.closes(line))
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
    fn it_never_shows_as_text_while_it_is_written() {
        let source = format!("```\ncode\n```{READ}");
        for (end, _) in source.char_indices() {
            let reply = parse(&source[..end], false);
            assert!(!reply.text.contains('<'), "{:?}", reply.text);
        }
    }
}
