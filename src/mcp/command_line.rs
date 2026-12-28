//! A program and its arguments as one line, the way people type it. No shell reads it: a backslash is
//! only a backslash, and `"` holds words together. Inside of those, `""` is one `"`.

pub fn split(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                word.get_or_insert_default().push('"');
            }
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            _ if letter.is_whitespace() && !quoted => words.extend(word.take()),
            _ => word.get_or_insert_default().push(letter),
        }
    }
    if quoted {
        return Err("A \" in the command is not closed".to_owned());
    }
    words.extend(word);
    Ok(words)
}

pub fn join<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let quote = |word: &str| match word.is_empty() || word.contains(|letter: char| letter.is_whitespace() || letter == '"') {
        true => format!("\"{}\"", word.replace('"', "\"\"")),
        false => word.to_owned(),
    };
    words.into_iter().map(quote).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_and_its_words() {
        let line = r#""C:\Program Files\nodejs\npx.cmd"  -y @playwright/mcp@latest "" "say ""hi""""#;
        let words = split(line).unwrap();
        assert_eq!(words, [r"C:\Program Files\nodejs\npx.cmd", "-y", "@playwright/mcp@latest", "", "say \"hi\""]);
        assert_eq!(split(&join(words.iter().map(String::as_str))).unwrap(), words);
        assert!(split("  ").unwrap().is_empty() && split("a \"b").is_err());
    }
}
