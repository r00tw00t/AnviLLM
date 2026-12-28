//! Where the value of a parameter stops. File contents may contain the same tags, even a whole
//! example of a call, so an end only counts when the call goes on properly after it.

use super::parse::{starts_bare_call, CLOSE, FUNCTION, FUNCTION_END, OPEN, PARAMETER, PARAMETER_END};

pub(super) fn value_end(value: &str, bare: bool) -> Option<usize> {
    let mut ends = value.match_indices(PARAMETER_END).map(|(at, _)| at).filter(|&at| goes_on(&value[at + PARAMETER_END.len()..], bare));
    let first = ends.next()?;
    if !inside_example(&value[..first]) {
        return Some(first);
    }
    // An example that never ends is only a few tags, and then the first end is the right one.
    Some(ends.find(|&at| !inside_example(&value[..at])).unwrap_or(first))
}

fn goes_on(after: &str, bare: bool) -> bool {
    let after = after.trim_start();
    let ends = |after: &str| after.trim_start().starts_with(CLOSE);
    after.starts_with(PARAMETER)
        || ends(after)
        || after.strip_prefix(FUNCTION_END).is_some_and(|after| {
            let next = after.trim_start();
            ends(after) || (bare && (next.is_empty() || starts_bare_call(next)))
        })
}

/// More calls have begun in this text than ended.
fn inside_example(text: &str) -> bool {
    let begun = |&(at, _): &(usize, &str)| text[at + OPEN.len()..].trim_start().starts_with(FUNCTION);
    text.match_indices(OPEN).filter(begun).count() > text.matches(CLOSE).count()
}

#[cfg(test)]
mod tests {
    use crate::tools::parse;

    fn write(content: &str) -> String {
        format!("<tool_call>\n<function=write_file>\n<parameter=path>\na.md\n</parameter>\n<parameter=content>\n{content}\n</parameter>\n</function>\n</tool_call>")
    }

    fn contents(source: &str) -> Vec<String> {
        parse(source, true).calls.into_iter().map(|call| call.unwrap().get("content").unwrap().to_owned()).collect()
    }

    #[test]
    fn a_file_with_examples_of_calls_is_whole() {
        let one = format!("# How\n\n{}\n\nThat was it.", write("x"));
        let two = format!("{one}\n{}\nEnd.", write(&one));
        for text in [&one, &two] {
            assert_eq!(contents(&write(text)), [text.as_str()]);
        }
        assert_eq!(contents(&format!("{}\n{}", write(&one), write("b"))), [one.as_str(), "b"]);
    }

    #[test]
    fn an_example_without_an_end_takes_nothing_with_it() {
        for text in ["<tool_call>\n<function=read_file>", "a <tool_call> b", "</tool_call>\n</parameter>", "<tool_call>\n<tool_call>\n<function="] {
            assert_eq!(contents(&format!("{}\n{}", write(text), write("b"))), [text, "b"]);
        }
    }
}
