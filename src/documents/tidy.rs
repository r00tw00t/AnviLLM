//! Makes the text of a document fit to be read by a model and searched line by line.

/// Letters in a line. The file tools cut longer lines, and a paragraph in Word is one line.
const WIDTH: usize = 160;

/// Takes out what can't be seen, and writes letters that were joined for looks one by one. Hidden letters could
/// also tell the model something that the user doesn't see.
pub fn clean(text: &str, into: &mut String) {
    for letter in text.chars() {
        match letter {
            '\u{A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' => into.push(' '),
            '\u{AD}' | '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            | '\u{E0000}'..='\u{E007F}' => {}
            // Where Word's fonts with symbols keep their bullets.
            '\u{F000}'..='\u{F0FF}' => into.push('•'),
            '\u{FB00}' => into.push_str("ff"),
            '\u{FB01}' => into.push_str("fi"),
            '\u{FB02}' => into.push_str("fl"),
            '\u{FB03}' => into.push_str("ffi"),
            '\u{FB04}' => into.push_str("ffl"),
            '\u{FB05}' | '\u{FB06}' => into.push_str("st"),
            '\n' | '\t' => into.push(letter),
            _ if letter.is_control() => {}
            _ => into.push(letter),
        }
    }
}

/// Adds a paragraph in lines of at most [`WIDTH`]. The later ones begin with `indent`.
pub fn wrap(paragraph: &str, indent: &str, into: &mut String) {
    for (at, line) in paragraph.split('\n').enumerate() {
        let mut rest = line.trim_end();
        let mut first = at == 0;
        loop {
            if !first {
                into.push_str(indent);
            }
            first = false;
            let Some((most, _)) = rest.char_indices().nth(WIDTH) else {
                into.push_str(rest);
                into.push('\n');
                break;
            };
            // Languages without spaces are cut anywhere. Not inside the spaces that a line starts with.
            let start = rest.len() - rest.trim_start().len();
            let end = rest[..most].rfind(' ').filter(|&end| end > start).unwrap_or(most);
            into.push_str(rest[..end].trim_end());
            into.push('\n');
            rest = rest[end..].trim_start();
        }
    }
}

/// Ends the text after a whole line. Says whether anything was left out.
pub fn cut(text: &mut String, most: usize) -> bool {
    if text.len() <= most {
        return false;
    }
    let most = (0..=most).rev().find(|&at| text.is_char_boundary(at)).unwrap_or(0);
    text.truncate(text[..most].rfind('\n').map_or(most, |at| at + 1));
    true
}
