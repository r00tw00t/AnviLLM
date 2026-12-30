//! Stands in for the real tools. It works on a few made-up files in memory, so nothing on the
//! computer is read, changed or run.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use super::catalog::{RUN_COMMAND, WRITE_FILE};
use super::diff::{compare, Line};
use super::{Call, Outcome, ToolRunner};

const FILES: [(&str, &str); 4] = [
    ("Cargo.toml", "[package]\nname = \"speedtest\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    ("README.md", "# speedtest\n\nMeasures tokens per second.\n"),
    ("src/main.rs", "mod speed;\n\nfn main() {\n    println!(\"{:.1} tok/s\", speed::speed(310, 10.0));\n}\n"),
    ("src/speed.rs", "/// Tokens per second for one reply.\npub fn speed(tokens: u32, seconds: f32) -> f32 {\n    tokens as f32 / seconds\n}\n\n#[cfg(test)]\nmod tests {\n    use super::speed;\n\n    #[test]\n    fn no_time_means_no_speed() {\n        assert_eq!(speed(12, 0.0), 0.0);\n    }\n}\n"),
];

pub struct SimulatedRunner {
    files: BTreeMap<String, String>,
    running: Option<(Instant, Call)>,
}

impl SimulatedRunner {
    pub fn new() -> Self {
        let files = FILES.iter().map(|(path, text)| (path.to_string(), text.to_string()));
        Self { files: files.collect(), running: None }
    }

    /// The file's text before and after the call.
    fn change(&self, call: &Call) -> Result<(String, String), String> {
        let path = path(call);
        let get = |name| call.get(name).unwrap_or_default();
        let old = self.files.get(&path).cloned();
        if call.tool.name != WRITE_FILE {
            let old = old.ok_or(format!("There is no file {path}."))?;
            return match old.matches(get("old_string")).count() {
                1 => Ok((old.clone(), old.replacen(get("old_string"), get("new_string"), 1))),
                0 => Err("old_string is not in the file. Read it again.".to_owned()),
                count => Err(format!("old_string is there {count} times. Add more lines.")),
            };
        }
        if call.get("part").is_some() {
            return Err("The prototype can't write in parts.".to_owned());
        }
        let text = get("content").to_owned();
        match (call.get("mode").unwrap_or("create"), old) {
            ("create", Some(_)) => Err(format!("{path} is there already. Use mode replace.")),
            ("append", Some(old)) => Ok((old.clone(), old + &text)),
            (_, old) => Ok((old.unwrap_or_default(), text)),
        }
    }

    fn carry_out(&mut self, call: &Call) -> Outcome {
        let mut changes = Vec::new();
        let result = if call.tool.changes_files {
            self.change(call).map(|(old, new)| {
                changes = compare(&old, &new);
                let count = new.lines().count();
                self.files.insert(path(call), new);
                format!("Saved, {count} lines.")
            })
        } else {
            self.look(call)
        };
        let worked = result.is_ok();
        Outcome {
            worked,
            for_model: result.unwrap_or_else(|error| error),
            changes,
            undo: None,
            undo_copy_failed: false,
        }
    }

    /// Calls that only read, and the pretended commands.
    fn look(&self, call: &Call) -> Result<String, String> {
        let path = path(call);
        if call.tool.name == RUN_COMMAND {
            return self.command(call);
        }
        let list = |lines: Vec<String>| match lines.is_empty() {
            true => "Nothing found.".to_owned(),
            false => lines.join("\n"),
        };
        if call.tool.name == "list_dir" {
            let inside = |name: &&String| path == "." || name.starts_with(&format!("{path}/"));
            return Ok(list(self.files.keys().filter(inside).cloned().collect()));
        }
        if call.tool.name == "search_file" {
            let pattern = call.get("pattern").unwrap_or_default();
            let found = self.files.iter().filter(|(name, _)| path == "." || name.starts_with(&path));
            let lines = found.flat_map(|(name, text)| {
                let hits = text.lines().enumerate().filter(|(_, line)| line.contains(pattern));
                hits.map(move |(at, line)| format!("{name}:{}: {}", at + 1, line.trim()))
            });
            return Ok(list(lines.collect()));
        }
        let text = self.files.get(&path).ok_or(format!("There is no file {path}."))?;
        let number = |name| call.get(name).and_then(|value| value.parse::<usize>().ok());
        let numbered = text.lines().enumerate().map(|(at, line)| format!("{:>4}  {line}", at + 1));
        Ok(match call.tool.name {
            "read_file" => {
                let skip = number("offset").unwrap_or(1).saturating_sub(1);
                let lines = numbered.skip(skip).take(number("limit").unwrap_or(usize::MAX));
                list(lines.collect())
            }
            "get_file_outline" => list(numbered.filter(|line| line.contains("fn ")).collect()),
            _ => "No errors found.".to_owned(),
        })
    }

    fn command(&self, call: &Call) -> Result<String, String> {
        let words = call.command().unwrap_or_default().join(" ");
        if words != "cargo test" {
            return Ok(format!("(Simulated) {words} finished."));
        }
        let head = "running 1 test\ntest speed::tests::no_time_means_no_speed ...";
        match self.files["src/speed.rs"].contains("return 0.0") {
            true => Ok(format!("{head} ok\n\ntest result: ok. 1 passed; 0 failed")),
            false => Err(format!(
                "{head} FAILED\n\nassertion `left == right` failed\n  left: inf\n right: 0.0\n\n\
                 test result: FAILED. 0 passed; 1 failed"
            )),
        }
    }
}

impl ToolRunner for SimulatedRunner {
    fn preview(&mut self, call: &Call, _folder: &Path) -> Result<Vec<Line>, String> {
        if !call.tool.changes_files {
            return Ok(Vec::new());
        }
        self.change(call).map(|(old, new)| compare(&old, &new))
    }

    fn start(&mut self, call: &Call, _folder: &Path) {
        let time = if call.tool.name == RUN_COMMAND { 2400 } else { 500 };
        self.running = Some((Instant::now() + Duration::from_millis(time), call.clone()));
    }

    fn poll(&mut self) -> Option<Outcome> {
        let (_, call) = self.running.take_if(|(end, _)| Instant::now() >= *end)?;
        Some(self.carry_out(&call))
    }

    fn cancel(&mut self) -> Option<Outcome> {
        self.running = None;
        None
    }
}

fn path(call: &Call) -> String {
    let path = call.get("path").unwrap_or(".").replace('\\', "/");
    path.trim_start_matches("./").trim_end_matches('/').to_owned()
}
