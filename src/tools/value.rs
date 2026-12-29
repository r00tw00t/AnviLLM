//! Where the value of a parameter stops. File contents may contain the same tags, even a whole
//! example of a call, so an end only counts when the call goes on properly after it.

use super::parse::{read_call, starts_bare_call, CLOSE, FUNCTION, FUNCTION_END, OPEN, PARAMETER, PARAMETER_END};

pub(super) fn value_end(value: &str, bare: bool, deep: bool) -> Option<usize> {
    let mut ends = value.match_indices(PARAMETER_END).map(|(at, _)| at).filter(|&at| goes_on(&value[at + PARAMETER_END.len()..], bare));
    let first = ends.next()?;
    let (inside, owns_inner) = Balance::state_at(value, first);
    if !inside || (deep && !owns_inner && ends_call(&value[first + PARAMETER_END.len()..], bare)) {
        return Some(first);
    }
    let balance = Balance::new(value);
    // An example that never ends is only a few tags, and then the first end is the right one.
    Some(ends.find(|&at| !balance.inside(at)).unwrap_or(first))
}

/// How many examples are open before each place, counted once for the whole value.
struct Balance {
    marks: Vec<(usize, i32)>,
    sums: Vec<i32>,
}

fn events(text: &str) -> Vec<(usize, i32)> {
    let mut events: Vec<(usize, i32)> = text
        .match_indices(OPEN)
        .filter(|&(at, _)| text[at + OPEN.len()..].trim_start().starts_with(FUNCTION))
        .map(|(at, _)| (at, 1))
        .collect();
    events.extend(text.match_indices(CLOSE).map(|(at, _)| (at, -1)));
    events.extend(text.match_indices(PARAMETER).map(|(at, _)| (at, 2)));
    events.extend(text.match_indices(PARAMETER_END).map(|(at, _)| (at, -2)));
    events.sort_unstable_by_key(|&(at, _)| at);
    events
}

impl Balance {
    fn new(text: &str) -> Self {
        let (mut marks, mut sums, mut sum) = (Vec::new(), vec![0], 0);
        for (at, kind) in events(text) {
            if kind == 1 || kind == -1 {
                sum += kind;
                marks.push((at, kind));
                sums.push(sum);
            }
        }
        Self { marks, sums }
    }

    /// Whether an example is open before `at`, and whether `at` closes a parameter inside one.
    fn state_at(text: &str, at: usize) -> (bool, bool) {
        let (mut sum, mut examples, mut parameters) = (0, Vec::new(), Vec::new());
        for (pos, kind) in events(&text[..at]) {
            match kind {
                1 | -1 => {
                    sum += kind;
                    if kind > 0 {
                        examples.push(pos);
                    } else {
                        examples.pop();
                    }
                }
                2 => parameters.push(pos),
                _ => {
                    parameters.pop();
                }
            }
        }
        let inner = parameters.pop().is_some_and(|start| examples.last().is_some_and(|&example| start > example));
        (sum > 0, inner)
    }

    fn inside(&self, at: usize) -> bool {
        self.sums[self.marks.partition_point(|&(pos, _)| pos < at)] > 0
    }
}

/// This end closes the call itself, and what comes after it is no example's closing tags.
fn ends_call(after: &str, bare: bool) -> bool {
    let Some(after) = after.trim_start().strip_prefix(FUNCTION_END) else { return false };
    let after = after.trim_start();
    let rest = match bare {
        true => after.strip_prefix(CLOSE).unwrap_or(after),
        false => match after.strip_prefix(CLOSE) {
            Some(rest) => rest,
            None => return false,
        },
    };
    let next = rest.trim_start();
    if !next.starts_with(OPEN) {
        if next.is_empty() {
            return true;
        }
        if !starts_bare_call(next) {
            return false;
        }
        let mut after = next;
        while starts_bare_call(after) {
            let (call, end, recovered) = read_call(after, true, false);
            if call.is_none() || (recovered && after[end..].trim().is_empty()) {
                return false;
            }
            after = after[end..].trim_start();
        }
        return clean_tail(after);
    }
    let mut after = next;
    while let Some(body) = after.strip_prefix(OPEN) {
        let (call, end, recovered) = read_call(body, false, false);
        // A broken opening may have eaten a real call that stands after it.
        if recovered {
            if let Some(at) = body.find(OPEN) {
                after = &body[at..];
                continue;
            }
        }
        if call.is_none() || (recovered && body[end..].trim().is_empty()) {
            return false;
        }
        after = body[end..].trim_start();
    }
    clean_tail(after)
}

fn clean_tail(after: &str) -> bool {
    ![PARAMETER_END, FUNCTION_END, CLOSE].iter().any(|tag| after.contains(tag))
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

    #[test]
    fn an_unfinished_example_does_not_take_the_next_call() {
        let next = write("b</tool_call>");
        let both = format!("{}\n{}", write("<tool_call>\n<function=read_file>"), next);
        assert_eq!(contents(&both), ["<tool_call>\n<function=read_file>", "b</tool_call>"]);
    }

    #[test]
    fn a_wrapped_example_and_a_bare_example_stay_whole() {
        let bare = "<function=read_file>\n<parameter=path>\nb\n</parameter>\n</function>";
        let content = format!("{}\n{bare}", write("x"));
        assert_eq!(contents(&write(&content)), [content.as_str()]);
    }

    #[test]
    fn a_malformed_opening_does_not_prove_the_end() {
        let content = format!("{}\n<tool_call>\nnot a call", write("x"));
        assert_eq!(contents(&write(&content)), [content.as_str()]);
    }

    #[test]
    fn a_later_example_does_not_borrow_the_enclosing_terminators() {
        let text = "<tool_call>\n<function=read_file>\n<parameter=path>\na\n</parameter>\n</function>\n</tool_call>\n<tool_call>\n<function=write_file>\n<parameter=path>\nb.md\n</parameter>\n<parameter=content>\n</tool_call>";
        assert_eq!(contents(&write(text)), [text]);
    }

    #[test]
    fn a_real_next_call_keeps_its_own_literal_close() {
        let example = write("x");
        let next = write("b</tool_call>");
        assert_eq!(contents(&format!("{}\n{}", write(&example), next)), [example.as_str(), "b</tool_call>"]);
    }

    #[test]
    fn many_calls_with_unfinished_examples_stay_quick() {
        let one = write("<tool_call>\n<function=read_file>");
        let source = (0..256).map(|_| one.as_str()).collect::<Vec<_>>().join("\n");
        let started = std::time::Instant::now();
        assert_eq!(contents(&source).len(), 256);
        assert!(started.elapsed().as_secs() < 5, "took {:?}", started.elapsed());
    }
}
