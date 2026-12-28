//! The head of a `SKILL.md`, between two lines of `---`. It is YAML, but only two texts of it are
//! needed, so this reads the ways in which people write a text there and skips all else.

#[derive(Default, PartialEq, Debug)]
pub struct Front {
    pub name: String,
    pub description: String,
}

/// The head, and the instructions below it. `None` without a head.
pub fn split(text: &str) -> Option<(Front, &str)> {
    let rest = text.trim_start().strip_prefix("---")?;
    let (first, rest) = rest.split_once('\n')?;
    if !first.trim().is_empty() {
        return None;
    }
    let mut end = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some((read(&rest[..end]), rest[end + line.len()..].trim()));
        }
        end += line.len();
    }
    None
}

fn read(head: &str) -> Front {
    let mut front = Front::default();
    let mut lines = head.lines().peekable();
    while let Some(line) = lines.next() {
        // What is indented belongs to a name above it, such as `metadata`.
        let Some((name, value)) = line.split_once(':').filter(|_| !line.starts_with([' ', '\t', '#'])) else { continue };
        let mut below = Vec::new();
        while let Some(more) = lines.next_if(|line| line.trim().is_empty() || line.starts_with([' ', '\t'])) {
            below.push(more.trim());
        }
        let place = match name.trim().trim_matches(['"', '\'']) {
            "name" => &mut front.name,
            "description" => &mut front.description,
            _ => continue,
        };
        *place = value_of(value.trim(), &below);
    }
    front
}

/// Always one line in the end, because it stands in a list.
fn value_of(first: &str, below: &[&str]) -> String {
    // `>` and `|`, also with signs such as `>-`, say that the text is below.
    let block = first.starts_with(['>', '|']);
    let whole = if block { below.join(" ") } else { format!("{first} {}", below.join(" ")) };
    let whole = whole.split_whitespace().collect::<Vec<_>>().join(" ");
    match whole.chars().next() {
        _ if block => whole,
        Some('"') => quoted(&whole, '"'),
        Some('\'') => quoted(&whole, '\''),
        Some('#') | None => String::new(),
        Some(_) => whole.split_once(" #").map_or(whole.as_str(), |(text, _)| text).trim_end().to_owned(),
    }
}

/// `'` is doubled inside its own quotes, and `"` has a stroke before it.
fn quoted(text: &str, mark: char) -> String {
    let mut out = String::new();
    let mut letters = text.chars().skip(1).peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\'' if mark == '\'' && letters.next_if_eq(&'\'').is_some() => out.push('\''),
            '\\' if mark == '"' => match letters.next() {
                Some('n' | 't' | 'r') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            },
            letter if letter == mark => break,
            letter => out.push(letter),
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description(head: &str) -> String {
        split(&format!("---\n{head}\n---\nText")).unwrap().0.description
    }

    #[test]
    fn reads_the_two_texts_and_leaves_the_rest() {
        let text = "\u{20}\n---\r\nname: three-js\r\nlicense: MIT\r\nmetadata:\r\n  name: other\r\n  description: no\r\ndescription: Makes 3D: pages. # note\r\n---\r\n\r\n# Title\r\n---\r\nEnd\r\n";
        let (front, body) = split(text).unwrap();
        assert_eq!(front, Front { name: "three-js".into(), description: "Makes 3D: pages.".into() });
        assert_eq!(body, "# Title\r\n---\r\nEnd");
    }

    #[test]
    fn a_text_can_be_written_in_many_ways() {
        for head in [
            "description: Use it, when needed",
            "description: \"Use it, when needed\" # why",
            "description: 'Use it, when needed'",
            "description: >-\n  Use it,\n\n  when needed\nlicense: MIT",
            "description: |\n  Use it,\n  when needed",
            "description:\n  Use it,\n  when needed",
            "\"description\": Use it,\n  when needed",
        ] {
            assert_eq!(description(head), "Use it, when needed", "{head}");
        }
        assert_eq!(description("description: 'It''s'"), "It's");
        assert_eq!(description(r#"description: "a \"b\" \\ c""#), r#"a "b" \ c"#);
        assert_eq!(description("description: C# and #1"), "C# and");
        assert_eq!(description("description:"), "");
        assert_eq!(description("description: \""), "");
    }

    #[test]
    fn without_a_whole_head_there_is_none() {
        for text in ["", "---", "---\n", "# Title", "---\nname: a", "--- a\nname: a\n---\n", "----\n---\n"] {
            assert_eq!(split(text), None, "{text}");
        }
    }
}
