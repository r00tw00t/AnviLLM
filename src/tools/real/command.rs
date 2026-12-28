//! `run_command`: compilers and cargo, without a shell.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::{inside, joined, place, process, rules};
use crate::tools::Call;

const MOST_TIME: Duration = Duration::from_secs(120);

pub fn run(call: &Call, folder: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let words = call.command().unwrap_or_default();
    rules::check(&words)?;
    let place = place::existing(folder, call.get("cwd").unwrap_or("."))?;
    if !place.path.is_dir() {
        return Err(format!("{} is not a folder.", place.name));
    }
    let root = place::existing(folder, ".")?.path;
    let name = rules::plain_name(&words[0]);
    if let Some(argument) = inside::led_out(&name, &joined::apart(&name, &words[1..]), &place.path, &root) {
        return Err(format!("The argument {argument} can't be used: a link in it leads out of the project folder."));
    }
    let program = process::find(&words[0], folder)?;
    let finished = process::run(&program, &words[1..], &place.path, MOST_TIME, cancel)?;
    let output = match finished.output.is_empty() {
        true => "It printed nothing.",
        false => finished.output.trim_end(),
    };
    match finished.code {
        Some(0) => Ok(format!("Exit code 0.\n{output}")),
        Some(code) => Err(format!("Exit code {code}.\n{output}")),
        None if finished.too_slow => {
            Err(format!("Ended after {} seconds, it took too long.\n{output}", MOST_TIME.as_secs()))
        }
        None => Err(format!("It was ended before it finished.\n{output}")),
    }
}
