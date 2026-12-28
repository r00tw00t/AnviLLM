//! What the user and the model read about a page.

use super::history::History;
use super::look::{Problem, Seen};
use super::{Check, State};

/// More errors than this are mostly the same mistake again.
const MOST_ERRORS: usize = 8;

const WHO: &str = "This is AnviLLM's automatic check, not a message from the user.";

/// Where it comes from in nearly every page, and small models don't think of the rounding.
const NAN: &str = "NaN mostly comes from Math.pow or ** of a negative number, Math.sqrt of one, 0 / 0, or a value that is undefined. \
    Check the first and the last step of a loop: rounding can make (1 - 0.7) / 0.3 a little more than 1, so 1 minus that is negative. \
    Math.max(0, ...) around it helps.";

/// The last part of a path.
pub fn name(page: &str) -> &str {
    page.rsplit(['/', '\\']).next().unwrap_or(page)
}

pub fn looking(page: &str) -> Check {
    Check { label: format!("Checking {page}"), state: State::Looking, ..Check::default() }
}

pub fn unknown(page: &str, reason: &str) -> Check {
    Check { label: format!("Could not check {page}: {reason}"), ..Check::default() }
}

/// `asks`: the model may still be told.
pub fn judge(page: &str, seen: &Result<Seen, Problem>, asks: bool, history: &History) -> Check {
    let seen = match seen {
        Ok(seen) => seen,
        Err(Problem::Stopped) => return unknown(page, "stopped"),
        Err(Problem::Slow(_)) => return unknown(page, "it renders too slowly without the GPU"),
        Err(Problem::Other(problem)) => return unknown(page, problem),
    };
    // Something that is missing here is there on the user's screen, so errors may come from that.
    if !seen.missed.is_empty() {
        let details = format!("Not loaded:\n{}", seen.missed.join("\n"));
        return Check { details, ..unknown(page, "it needs something from the internet") };
    }
    if !seen.too_large.is_empty() {
        let details = format!("Larger than 48 MB, so the hidden browser didn't get it:\n{}", seen.too_large.join("\n"));
        return Check { details, ..unknown(page, "it uses a file that is too large for the check") };
    }
    if !seen.errors.is_empty() {
        return with_errors(page, &seen.errors, asks, history);
    }
    if seen.no_3d {
        return unknown(page, "3D doesn't work in the hidden browser");
    }
    let good = Check { label: format!("Checked {page}, no errors"), state: State::Good, ..Check::default() };
    match asks && seen.picture.is_some() {
        true => Check { for_model: about_picture(page, seen), ..good },
        false => good,
    }
}

fn with_errors(page: &str, errors: &[String], asks: bool, history: &History) -> Check {
    let count = if errors.len() == 1 { "1 error".to_owned() } else { format!("{} errors", errors.len()) };
    let same = errors.iter().any(|error| history.had(error));
    let label = match (same, history.repairs) {
        (false, _) if asks => format!("Found {count} in {page}"),
        (true, 0 | 1) => format!("{page} still has the same error after a fix"),
        (true, repairs) => format!("{page} still has the same error after {repairs} fixes"),
        (false, _) => format!("{page} still has {count}"),
    };
    Check {
        label,
        state: State::Bad,
        details: errors.join("\n"),
        for_model: if asks { about_errors(page, errors, same, history) } else { String::new() },
    }
}

fn about_errors(page: &str, errors: &[String], same: bool, history: &History) -> String {
    let shown = &errors[..errors.len().min(MOST_ERRORS)];
    let list: String = shown.iter().map(|error| format!("\n- {error}")).collect();
    let mut parts = vec![format!("[{WHO} {page} was opened in a hidden browser, and it reported:{list}")];
    if same {
        parts.push("The same error was there before your last repair, so that repair did not remove the cause. Don't try it again.".to_owned());
        parts.extend(history.repair.as_ref().map(|repair| format!("It changed {repair}")));
    }
    if let Some(first) = &history.first {
        parts.push(match same {
            true => format!("First suspect: your last change before the error was first seen, then at {first}"),
            false => format!("If the page worked before, look first at your last change, {first}"),
        });
    }
    if errors.iter().any(|error| error.contains("NaN")) {
        parts.push(NAN.to_owned());
    }
    parts.push(match same {
        true => "Work out the values at that place before you change anything, then repair only the cause with your tools. If you \
                 can't find it, say so plainly instead of calling it repaired.]",
        false => "Find the cause in the file and repair only that with your tools. Then say in one short sentence what was wrong.]",
    }.to_owned());
    parts.join("\n\n")
}

fn about_picture(page: &str, seen: &Seen) -> String {
    let mut facts = vec![if seen.moves { "The page moves." } else { "Nothing moved between two pictures taken 2 seconds apart." }];
    if seen.empty {
        facts.push("Nearly the whole picture has one colour, so the page may be empty.");
    }
    if seen.other_light {
        facts.push("It ran with another version of three.js, so light can look a little different for the user.");
    }
    if !seen.left_out.is_empty() {
        facts.push("Pictures or fonts from the internet are missing here, but not for the user.");
    }
    format!(
        "[{WHO} {page} was opened in a hidden browser of 1280 x 800 pixels without errors. The picture shows it \
         3 seconds after loading. {}\n\nCompare it with what the user asked for. If something is clearly broken, \
         such as an empty page or text that overlaps or is cut off, repair only that with your tools. Don't \
         change what is only a matter of taste. If nothing is broken, change nothing and say so in one short \
         sentence.]",
        facts.join(" ")
    )
}
