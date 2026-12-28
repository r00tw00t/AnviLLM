//! The difference between two versions of a text, line by line.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Change {
    Same,
    Added,
    Removed,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Line {
    pub change: Change,
    /// Line in the new text, or in the old one for a removed line. `None` marks left-out lines.
    pub number: Option<usize>,
    pub text: String,
}

/// Unchanged lines shown around a change.
const AROUND: usize = 2;
/// Above this many pairs of lines, the middle is shown as fully replaced.
const MOST_PAIRS: usize = 1_000_000;

/// The changed lines with a little around them. Empty when nothing changed.
pub fn compare(old: &str, new: &str) -> Vec<Line> {
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    shorten(whole(&old, &new).0)
}

/// Every line of both, for work that depends on which ones stay. `None` when the part that changed is too long
/// to tell.
pub fn exact(old: &[&str], new: &[&str]) -> Option<Vec<Line>> {
    let (lines, exact) = whole(old, new);
    exact.then_some(lines)
}

/// Every line of both, and whether all that stay are known as such.
fn whole(old: &[&str], new: &[&str]) -> (Vec<Line>, bool) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let most = old.len().min(new.len()) - start;
    let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let same = |at: usize| Line {
        change: Change::Same,
        number: Some(at + 1),
        text: new[at].to_owned(),
    };
    let mut lines: Vec<Line> = (0..start).map(same).collect();
    let (old, middle_of_new) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    lines.extend(middle(old, middle_of_new, start));
    lines.extend((new.len() - end..new.len()).map(same));
    (lines, are_few(old, middle_of_new))
}

fn are_few(old: &[&str], new: &[&str]) -> bool {
    old.len() * new.len() <= MOST_PAIRS
}

/// Compare the part between the common start and end by its longest common lines. Leaves out nothing.
fn middle(old: &[&str], new: &[&str], first: usize) -> Vec<Line> {
    let width = new.len() + 1;
    let small = are_few(old, new);
    // How many lines the two rests have in common, from every pair of places.
    let mut common = vec![0u32; if small { (old.len() + 1) * width } else { 0 }];
    if small {
        for a in (0..old.len()).rev() {
            for b in (0..new.len()).rev() {
                common[a * width + b] = if old[a] == new[b] {
                    common[(a + 1) * width + b + 1] + 1
                } else {
                    common[(a + 1) * width + b].max(common[a * width + b + 1])
                };
            }
        }
    }
    let line = |change, at: usize, text: &str| Line {
        change,
        number: Some(first + at + 1),
        text: text.to_owned(),
    };
    let (mut a, mut b) = (0, 0);
    let mut lines = Vec::new();
    while a < old.len() || b < new.len() {
        let both = a < old.len() && b < new.len();
        if small && both && old[a] == new[b] {
            lines.push(line(Change::Same, b, new[b]));
            (a, b) = (a + 1, b + 1);
        } else if a < old.len()
            && (b == new.len()
                || !small
                || common[(a + 1) * width + b] >= common[a * width + b + 1])
        {
            lines.push(line(Change::Removed, a, old[a]));
            a += 1;
        } else {
            lines.push(line(Change::Added, b, new[b]));
            b += 1;
        }
    }
    lines
}

/// Leave out unchanged lines that are far from every change.
fn shorten(lines: Vec<Line>) -> Vec<Line> {
    let changed: Vec<_> = lines.iter().map(|line| line.change != Change::Same).collect();
    let near = |at: usize| {
        let to = (at + AROUND + 1).min(changed.len());
        changed[at.saturating_sub(AROUND)..to].contains(&true)
    };
    let mut kept: Vec<Line> = Vec::new();
    let mut skipped = false;
    for (at, line) in lines.into_iter().enumerate() {
        if near(at) {
            if skipped && !kept.is_empty() {
                kept.push(Line { change: Change::Same, number: None, text: "⋯".to_owned() });
            }
            skipped = false;
            kept.push(line);
        } else {
            skipped = true;
        }
    }
    kept
}
