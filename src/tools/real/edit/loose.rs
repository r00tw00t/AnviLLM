//! Finds a piece whose spaces are not quite those of the file. Models often copy every word right
//! and the indentation wrong.
//!
//! Only whole lines count, and only a single place. Lines that the model wanted to keep stay as
//! they are in the file, letter for letter. The lines it adds move in or out as far as the ones
//! around them. Where that is not clear, nothing is changed.

mod indent;

use super::{plain, Edited};
use crate::tools::diff::{exact, Change};
use indent::Indent;

pub enum Found {
    Edited(Edited),
    /// The first lines of all places that fit.
    Many(Vec<usize>),
    No,
}

pub fn edit(text: &str, old: &str, new: &str) -> Found {
    let (old, new) = without_empty_edges(old, new);
    let looked_for: Vec<_> = old.iter().map(|line| plain(line)).collect();
    // The same words again: this change is about the spaces, so they must be right.
    if old.is_empty() || new.iter().map(|line| plain(line)).eq(looked_for.iter().cloned()) {
        return Found::No;
    }
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let plain_lines: Vec<_> = lines.iter().map(|line| plain(line)).collect();
    let fits = plain_lines.windows(old.len()).enumerate().filter(|(_, piece)| *piece == looked_for.as_slice());
    let places: Vec<_> = fits.map(|(at, _)| at).collect();
    let at = match places.as_slice() {
        [] => return Found::No,
        [at] => *at,
        many => return Found::Many(many.iter().map(|at| at + 1).collect()),
    };
    let end = at + old.len();
    let Some(piece) = replaced(&lines[at..end], &old, &new) else {
        return Found::No;
    };
    let note = format!(
        "Your old_string had other spaces than lines {} to {end} of the file. The lines you kept have the \
         file's spaces, and the new ones were indented to match.",
        at + 1
    );
    Found::Edited(Edited {
        text: [&lines[..at].concat(), &piece, &lines[end..].concat()].map(String::as_str).concat(),
        note: Some(note),
    })
}

/// Empty lines around the piece don't have to be in the file. `new` loses as many.
fn without_empty_edges<'t>(old: &'t str, new: &'t str) -> (Vec<&'t str>, Vec<&'t str>) {
    let (mut old, mut new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    for _ in 0..2 {
        while old.last().is_some_and(|line| line.trim().is_empty()) {
            old.pop();
            if new.last().is_some_and(|line| line.trim().is_empty()) {
                new.pop();
            }
        }
        old.reverse();
        new.reverse();
    }
    (old, new)
}

/// `lines` of the file with the step from `old` to `new` made in them. `None` when it isn't clear which lines stay,
/// or how far the new ones go in.
fn replaced(lines: &[&str], old: &[&str], new: &[&str]) -> Option<String> {
    let content = |line: &'_ str| line.trim_end_matches(['\r', '\n']).len();
    let indent = Indent::learn(old.iter().copied().zip(lines.iter().copied()));
    // A file can end its lines in both ways, and its last line in none.
    let usual = lines.iter().map(|line| &line[content(line)..]).find(|end| !end.is_empty()).unwrap_or("\n");
    let mut made: Vec<String> = Vec::new();
    let mut at = 0;
    for line in exact(old, new)? {
        match line.change {
            Change::Same => {
                made.push(lines[at].to_owned());
                at += 1;
            }
            Change::Removed => at += 1,
            Change::Added => made.push(indent.fit(&line.text)? + usual),
        }
    }
    // The model only wanted to delete these lines.
    let Some((last, rest)) = made.split_last_mut() else {
        return Some(String::new());
    };
    for line in rest.iter_mut().filter(|line| !line.ends_with('\n')) {
        line.push_str(usual);
    }
    let end = lines.last().map_or("", |line| &line[content(line)..]);
    last.truncate(content(last));
    last.push_str(end);
    Some(made.concat())
}
