use std::time::Duration;

use super::*;
use crate::tools::{advance, answer, parse, Activity, Answer, Approvals, Change, Mode, Progress, State};

mod copies;
mod early;
mod documents;
mod edits;
mod inside;
mod pages;
mod parts;
mod programs;
mod stopping;
#[cfg(windows)]
mod windows_links;

/// A project folder that goes away after the test, beside a file that nobody may touch.
pub(super) struct Project {
    pub(super) around: PathBuf,
    pub(super) folder: PathBuf,
    pub(super) runner: RealRunner,
}

impl Project {
    pub(super) fn new(files: &[(&str, &str)]) -> Self {
        let around = std::env::temp_dir().join(format!("anvillm-tools-{}", crate::storage::new_id()));
        let folder = around.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(around.join("secret.txt"), "secret\n").unwrap();
        for (name, text) in files {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self { around, folder, runner: RealRunner::default() }
    }

    pub(super) fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.join(name)).unwrap()
    }

    fn call(name: &str, arguments: &[(&str, &str)]) -> Call {
        let arguments: String = arguments
            .iter()
            .map(|(key, value)| format!("<parameter={key}>\n{value}\n</parameter>\n"))
            .collect();
        let text = format!("<tool_call>\n<function={name}>\n{arguments}</function>\n</tool_call>");
        parse(&text, true).calls.remove(0).unwrap()
    }

    /// Past the check of the words, straight to the tools.
    pub(super) fn run(&mut self, name: &str, arguments: &[(&str, &str)]) -> Outcome {
        let call = Self::call(name, arguments);
        self.runner.start(&call, &self.folder.clone());
        self.wait()
    }

    fn wait(&mut self) -> Outcome {
        loop {
            if let Some(outcome) = self.runner.poll() {
                return outcome;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn good(&mut self, name: &str, arguments: &[(&str, &str)]) -> String {
        let outcome = self.run(name, arguments);
        assert!(outcome.worked, "{}", outcome.for_model);
        outcome.for_model
    }

    fn bad(&mut self, name: &str, arguments: &[(&str, &str)]) -> String {
        let outcome = self.run(name, arguments);
        assert!(!outcome.worked, "{}", outcome.for_model);
        outcome.for_model
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.around);
    }
}

#[test]
fn reads_files_in_pieces() {
    let long: String = (1..=3000).map(|line| format!("line {line}\n")).collect();
    let mut project = Project::new(&[("a.txt", "one\r\ntwo\r\n"), ("long.txt", &long)]);
    assert_eq!(project.good("read_file", &[("path", "a.txt")]), "1  one\n   2  two".replacen('1', "   1", 1));
    let piece = project.good("read_file", &[("path", "long.txt"), ("offset", "10"), ("limit", "2")]);
    assert_eq!(piece, "  10  line 10\n  11  line 11\n[Lines 10 to 11 of 3000. Go on with offset 12.]");
    let start = project.good("read_file", &[("path", "long.txt")]);
    assert!(start.len() < look::MOST_LETTERS + 100 && start.contains("Go on with offset"));
    assert!(project.bad("read_file", &[("path", "b.txt")]).contains("list_dir"));
    assert!(project.bad("read_file", &[("path", ".")]).contains("folder"));
    assert!(project.bad("read_file", &[("path", "a.txt"), ("offset", "9")]).contains("only 2 lines"));
    std::fs::write(project.folder.join("b.bin"), [0, 1, 2, 255]).unwrap();
    assert!(project.bad("read_file", &[("path", "b.bin")]).contains("not a text file"));
}

#[test]
fn lists_searches_and_outlines() {
    let code = "use x;\n\npub struct A {\n    b: u8,\n}\n\nimpl A {\n    pub fn new() -> Self {\n    }\n}\n";
    let mut project = Project::new(&[
        ("src/a.rs", code),
        ("README.md", "# Title\n\nfn in text\n"),
        ("target/a.rs", "fn skipped() {}\n"),
    ]);
    let list = project.good("list_dir", &[("path", ".")]);
    assert_eq!(list, "src/\ntarget/\nREADME.md  20 B");
    assert_eq!(
        project.good("search_file", &[("pattern", r"\bfn \w+")]),
        "README.md:3: fn in text\nsrc/a.rs:8: pub fn new() -> Self {"
    );
    let plain = [("pattern", "new()"), ("literal", "true"), ("path", "src")];
    assert_eq!(project.good("search_file", &plain), "src/a.rs:8: pub fn new() -> Self {");
    assert!(project.good("search_file", &[("pattern", "nowhere")]).starts_with("Nothing found"));
    assert!(project.bad("search_file", &[("pattern", "(")]).contains("literal"));
    assert_eq!(
        project.good("get_file_outline", &[("path", "src/a.rs")]),
        "10 lines\n   3  pub struct A\n   7  impl A\n   8      pub fn new() -> Self"
    );
}

#[test]
fn edits_only_what_is_clear_and_keeps_line_ends() {
    let mut project = Project::new(&[("a.txt", "\u{feff}one\r\ntwo\r\ntwo\r\n"), ("mixed.txt", "a\r\nb\nc")]);
    let edit = |old, new| [("path", "a.txt"), ("old_string", old), ("new_string", new)];
    let outcome = project.run("edit_file", &edit("one\ntwo", "ONE\nand\ntwo"));
    assert!(outcome.worked, "{}", outcome.for_model);
    let changed = |kind| outcome.changes.iter().filter(|line| line.change == kind).count();
    assert_eq!((changed(Change::Added), changed(Change::Removed)), (2, 1));
    assert_eq!(project.read("a.txt"), "\u{feff}ONE\r\nand\r\ntwo\r\ntwo\r\n");
    assert!(project.bad("edit_file", &edit("two", "2")).contains("2 times, at lines 3, 4"));
    assert!(project.bad("edit_file", &edit("  ONE", "1")).contains("differs first at line 1"));
    assert!(project.bad("edit_file", &edit("", "1")).contains("empty"));
    assert!(project.bad("edit_file", &edit("ONE", "ONE")).contains("nothing"));
    project.good("edit_file", &[("path", "mixed.txt"), ("old_string", "c"), ("new_string", "d")]);
    assert_eq!(project.read("mixed.txt"), "a\r\nb\nd");
    // No half files are left behind.
    assert_eq!(std::fs::read_dir(&project.folder).unwrap().count(), 2);
}

#[test]
fn writes_files_whole_and_in_parts() {
    let mut project = Project::new(&[]);
    project.good("write_file", &[("path", "new/a.txt"), ("content", "one")]);
    assert_eq!(project.read("new/a.txt"), "one\n");
    assert!(project.bad("write_file", &[("path", "new/a.txt"), ("content", "x")]).contains("there already"));
    project.good("write_file", &[("path", "new/a.txt"), ("content", "two"), ("mode", "append")]);
    project.good("write_file", &[("path", "new/b.txt"), ("content", "x"), ("mode", "replace")]);
    assert_eq!(project.read("new/a.txt"), "one\ntwo\n");

    let part = |content, part| [("path", "long.txt"), ("content", content), ("part", part)];
    assert!(project.good("write_file", &part("1\n", "more")).contains("1 lines"));
    assert!(!project.folder.join("long.txt").exists());
    project.good("write_file", &part("3", "last"));
    assert_eq!(project.read("long.txt"), "1\n\n3\n");
    // A new question forgets the parts, so nothing old gets into a new file.
    project.good("write_file", &[("path", "c.txt"), ("content", "old"), ("part", "more")]);
    project.runner.new_question();
    project.good("write_file", &[("path", "c.txt"), ("content", "new"), ("part", "last")]);
    assert_eq!(project.read("c.txt"), "new\n");
    assert!(project.bad("write_file", &part("x", "more")).contains("there already"));
}

#[test]
fn the_user_sees_what_will_happen_or_is_not_asked() {
    let mut project = Project::new(&[("a.txt", "one\n")]);
    let folder = project.folder.clone();
    let mut approvals = Approvals::default();
    let edit = |old| Project::call("edit_file", &[("path", "a.txt"), ("old_string", old), ("new_string", "two")]);

    // A call that can't work is sent back without a question.
    let mut calls = [Activity::new(Ok(edit("missing"))), Activity::new(Ok(edit("one")))];
    let progress = advance(&mut calls, &mut approvals, Some(&folder), &mut project.runner);
    assert_eq!((progress, calls[0].state), (Progress::Asking, State::Failed));
    assert_eq!(calls[1].changes.len(), 2);

    // Someone changes the file while the question is open.
    std::fs::write(folder.join("a.txt"), "one\nmore\n").unwrap();
    answer(&mut calls, Answer::Allow, &mut approvals, Some(&folder), &mut project.runner);
    while advance(&mut calls, &mut approvals, Some(&folder), &mut project.runner) == Progress::Working {}
    assert_eq!(calls[1].state, State::Failed);
    assert!(calls[1].result.contains("changed while"));
    assert_eq!(project.read("a.txt"), "one\nmore\n");

    approvals.mode = Mode::Yolo;
    let mut calls = [Activity::new(Ok(edit("one")))];
    while advance(&mut calls, &mut approvals, Some(&folder), &mut project.runner) == Progress::Working {}
    assert_eq!(project.read("a.txt"), "two\nmore\n");
}

#[cfg(unix)]
#[test]
fn links_lead_nowhere_outside() {
    use std::os::unix::fs::symlink;
    let mut project = Project::new(&[("a.txt", "one\n"), (".git/config", "x\n")]);
    let secret = project.around.join("secret.txt");
    symlink(&secret, project.folder.join("link.txt")).unwrap();
    symlink(&project.around, project.folder.join("up")).unwrap();
    symlink(project.around.join("new.txt"), project.folder.join("nowhere.txt")).unwrap();
    symlink(project.folder.join(".git"), project.folder.join("docs")).unwrap();

    for path in ["link.txt", "up/secret.txt", "../secret.txt"] {
        assert!(project.bad("read_file", &[("path", path)]).contains("out of the project"), "{path}");
        let write = [("path", path), ("content", "x"), ("mode", "replace")];
        assert!(project.bad("write_file", &write).contains("out of the project"), "{path}");
    }
    assert!(!project.run("write_file", &[("path", "nowhere.txt"), ("content", "x")]).worked);
    assert!(!project.run("write_file", &[("path", "up/new.txt"), ("content", "x")]).worked);
    assert!(!project.around.join("new.txt").exists());
    // A link inside the project can't hide that a sensitive file is changed.
    let write = [("path", "docs/config"), ("content", "y"), ("mode", "replace")];
    assert!(project.bad("write_file", &write).contains(".git/config"));
    assert!(project.good("search_file", &[("pattern", "secret")]).starts_with("Nothing found"));
    assert_eq!(std::fs::read_to_string(secret).unwrap(), "secret\n");
}

#[test]
fn opens_only_files_that_are_there() {
    let mut project = Project::new(&[("pages/a.txt", "A")]);
    for path in ["pages", "gone.html", "../secret.txt"] {
        // Not from the model's text: that knows the tool only after the user has chosen it.
        let call = Call::known("open_file", vec![("path".to_owned(), path.to_owned())]).unwrap();
        project.runner.start(&call, &project.folder.clone());
        assert!(!project.wait().worked, "{path}");
    }
}
