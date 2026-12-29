//! Reads the text of a skill. Never leaves its folder, whatever a path or a link in it says.

use std::path::Path;

use super::front;
use crate::tools::{find_inside, load_text, problem_of_path};

pub const FILE: &str = "SKILL.md";
/// A `SKILL.md` above this is no instruction any more. The format advises less than 20,000 letters.
const MOST_BYTES: u64 = 256 * 1024;
/// About 6,000 tokens at once, like an added file. The model asks for the rest.
const MOST_LETTERS: usize = 24_000;
/// Names of other files, below the instructions.
const MOST_FILES: usize = 40;

/// A text file of the skill, however long. The problem is told in words.
pub fn whole(skill: &Path, file: &str) -> Result<String, String> {
    let outside = || format!("{file} is not a path inside the skill's folder, so it can't be read.");
    if problem_of_path(file).is_some() {
        return Err(outside());
    }
    // It also follows links, and says no when one leads out.
    let place = find_inside(skill, file).map_err(|_| outside())?;
    if !place.exists {
        return Err(format!("The skill has no file {file}."));
    }
    if file == FILE && place.path.metadata().is_ok_and(|about| about.len() > MOST_BYTES) {
        return Err(format!("{FILE} is larger than {} KB, too long for instructions.", MOST_BYTES / 1024));
    }
    if place.path.is_dir() {
        return Err(format!("{file} is a folder. Name a file in it."));
    }
    load_text(&place.path, file)
}

/// What stands below the head, for a message.
pub fn instructions(skill: &Path) -> Result<String, String> {
    let text = whole(skill, FILE)?;
    let body = front::split(&text).map_or(text.as_str(), |(_, body)| body);
    Ok(format!("{body}{}", beside(skill)))
}

/// What the model gets when it asks. `from` is a line, from 1, or line:letter.
pub fn part(skill: &Path, file: Option<&str>, from: &str) -> Result<String, String> {
    let (first_line, first_letter) = offset(from)?;
    let file = file.map(str::trim).filter(|file| !file.is_empty() && *file != FILE);
    let text = match file {
        Some(file) => whole(skill, file)?,
        None => instructions(skill)?,
    };
    if text.trim().is_empty() {
        return Ok("The file is empty.".to_owned());
    }
    let lines: Vec<_> = text.lines().collect();
    if first_line > lines.len() {
        return Err(format!("It has only {} lines.", lines.len()));
    }
    let (mut out, mut used) = (String::new(), 0);
    let (mut number, mut col, mut last, mut next) = (first_line, first_letter - 1, first_line, None);
    while let Some(line) = lines.get(number - 1) {
        let letters: Vec<char> = line.chars().collect();
        if col > letters.len() {
            return Err(format!("Line {number} has only {} letters.", letters.len()));
        }
        let rest = &letters[col..];
        let room = MOST_LETTERS.saturating_sub(used);
        if rest.len() + 1 > room {
            if out.is_empty() {
                let take = rest.len().min(room);
                out.extend(rest[..take].iter());
                last = number;
                if take < rest.len() {
                    next = Some((number, col + take + 1));
                } else if number < lines.len() {
                    next = Some((number + 1, 1));
                }
                break;
            }
            next = Some((number, 1));
            break;
        }
        out.extend(rest.iter());
        used += rest.len() + 1;
        last = number;
        out.push('\n');
        number += 1;
        col = 0;
    }
    if let Some((line, letter)) = next {
        let at = if letter == 1 { format!("{line}") } else { format!("{line}:{letter}") };
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out += &format!("[Lines {first_line} to {last} of {}. Go on with offset {at}.]", lines.len());
    }
    Ok(out.trim_end().to_owned())
}

fn offset(text: &str) -> Result<(usize, usize), String> {
    let (line, letter) = text.trim().split_once(':').unwrap_or((text.trim(), "1"));
    let bad = || "offset must be a whole number.".to_owned();
    let line = line.trim().parse::<usize>().map_err(|_| bad())?.max(1);
    let letter = letter.trim().parse::<usize>().map_err(|_| bad())?.max(1);
    Ok((line, letter))
}

/// The other files, so that the model knows what more it can read.
fn beside(skill: &Path) -> String {
    let mut files = Vec::new();
    let mut folders = vec![(skill.to_owned(), String::new(), 0)];
    while let Some((folder, before, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else { continue };
            let name = format!("{before}{name}");
            if kind.is_dir() && depth < 2 {
                folders.push((entry.path(), format!("{name}/"), depth + 1));
            } else if kind.is_file() && name != FILE && !name.starts_with('.') {
                files.push(name);
            }
        }
        if files.len() > 10 * MOST_FILES {
            break;
        }
    }
    if files.is_empty() {
        return String::new();
    }
    files.sort();
    let more = files.len().saturating_sub(MOST_FILES);
    files.truncate(MOST_FILES);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("\n\n[Other files of this skill, for read_skill: {}{more}. They are not in the project's folder.]", files.join(", "))
}
