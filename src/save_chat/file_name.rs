//! A name for the file, made from the chat's title.

use crate::tools::is_device;

/// Letters without the ending. Even with four bytes each that is a name every disk takes.
const LONGEST: usize = 60;

pub fn suggested(title: &str) -> String {
    // What Windows forbids. Linux has fewer rules, but the file may be sent to somebody.
    let forbidden = |letter: char| letter.is_control() || "<>:\"/\\|?*".contains(letter);
    let words = title.replace(forbidden, " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(LONGEST).collect();
    // Windows drops dots and spaces at the end, and Linux hides names that begin with a dot.
    let name = short.trim_matches(['.', ' ']);
    match name {
        "" => "Chat.md".to_owned(),
        name if is_device(name) => format!("Chat {name}.md"),
        name => format!("{name}.md"),
    }
}

#[cfg(test)]
mod tests {
    use super::suggested;

    #[test]
    fn a_title_becomes_a_name_that_every_system_takes() {
        assert_eq!(suggested("Hex game"), "Hex game.md");
        assert_eq!(suggested("Why does a/b: \"c\" fail?"), "Why does a b c fail.md");
        assert_eq!(suggested("..\\..\\secret"), "secret.md");
        assert_eq!(suggested("Räksmörgås 🦐"), "Räksmörgås 🦐.md");
        assert_eq!(suggested("con"), "Chat con.md");
        assert_eq!(suggested("..."), "Chat.md");
        assert_eq!(suggested(" \n"), "Chat.md");
        assert_eq!(suggested(&"å".repeat(100)).chars().count(), 63);
    }
}
