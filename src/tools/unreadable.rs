//! What the model and the user read about a command that isn't a JSON array. It names the command that
//! was sent. An example with another one would look as if that had been tried.

use super::hidden::is_hidden;
use super::real::refused_program;

/// Letters of the command that are repeated.
const LONGEST: usize = 80;

pub fn unreadable(argv: Option<&str>) -> String {
    let sent = argv.unwrap_or_default().trim();
    let program = program(sent);
    if program.is_empty() {
        return "argv is empty. Send a JSON array: the program, then each argument.".to_owned();
    }
    // With this program no other way to write it would help.
    if let Some(reason) = refused_program(program) {
        return reason;
    }
    format!(
        "This command could not be read: {}\nSend argv as a JSON array, each word in double quotes: \
         the program, then each argument.",
        in_one_line(sent)
    )
}

/// The first word, without its folder, whether it stands in an array or in a plain line.
fn program(sent: &str) -> &str {
    let start = sent.trim_start_matches(['[', ' ', '\n', '\r', '\t']);
    let quote = start.chars().next().filter(|first| ['"', '\''].contains(first));
    let word = match quote {
        Some(quote) => start[1..].split(quote).next(),
        None => start.split([' ', ',', ']', '\n', '\r', '\t']).next(),
    };
    word.unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default().trim()
}

fn in_one_line(sent: &str) -> String {
    let mut letters = sent.chars().map(|letter| if is_hidden(letter) { ' ' } else { letter });
    let mut line: String = letters.by_ref().take(LONGEST).collect();
    if letters.next().is_some() {
        line.push('…');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::unreadable;

    #[test]
    fn a_program_that_never_runs_is_named_with_those_that_do() {
        for argv in [
            "python -c \"print(len('a b'.split()))\"",
            "['python', '-c', 'print(1)']",
            "[\"C:\\\\Program Files\\\\Python\\\\python.exe\", '-c']",
            "[\"python\", \"-c\", \"print('\\u00e5')\"]",
            "python",
        ] {
            let message = unreadable(Some(argv));
            assert!(message.starts_with("python can't be run. These can: cargo, "), "{argv}: {message}");
        }
    }

    #[test]
    fn a_command_with_the_wrong_form_is_repeated() {
        let message = unreadable(Some("cargo build\n--release"));
        assert!(message.starts_with("This command could not be read: cargo build --release\n"), "{message}");
        assert!(message.contains("JSON array") && !message.contains("test"), "{message}");
        let long = unreadable(Some(&format!("cargo run {}", "å".repeat(500))));
        assert!(long.contains("åå…\n") && long.chars().count() < 250, "{long}");
        assert!(!unreadable(Some("gcc \u{202E}a.c")).contains('\u{202E}'));
    }

    #[test]
    fn nothing_at_all_is_said_to_be_empty() {
        for argv in [None, Some(""), Some("[]"), Some("[\"\"")] {
            assert!(unreadable(argv).starts_with("argv is empty"), "{argv:?}");
        }
    }
}
