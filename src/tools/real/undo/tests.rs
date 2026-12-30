use std::path::PathBuf;

use super::copies::{tidy_to, write};
use super::*;
use crate::tools::real::tests::Project;
use crate::tools::ToolRunner;

fn copies(project: &Project) -> PathBuf {
    project.around.join("copies")
}

/// A project whose runner keeps copies.
fn project(files: &[(&str, &str)]) -> Project {
    let mut project = Project::new(files);
    project.runner.copies = Some(copies(&project));
    project
}

fn write_file(project: &mut Project, name: &str, content: &str) -> Undo {
    let outcome = project.run("write_file", &[("path", name), ("mode", "replace"), ("content", content)]);
    assert!(outcome.worked, "{}", outcome.for_model);
    assert!(!outcome.undo_copy_failed && !outcome.for_model.contains("can't be undone"));
    outcome.undo.unwrap()
}

fn flip(project: &Project, undo: &mut Undo) -> Result<(), String> {
    turn_in(Some(&copies(project)), undo, &project.folder)
}

#[test]
fn an_append_without_copy_storage_still_succeeds_and_warns() {
    let mut project = Project::new(&[("a.txt", "old\n")]);
    let args = [("path", "a.txt"), ("mode", "append"), ("content", "new")];
    let saved = project.run("write_file", &args);
    assert!(saved.worked && saved.undo.is_none() && saved.undo_copy_failed);
    assert_eq!(project.read("a.txt"), "old\nnew\n");
    assert!(saved.for_model.starts_with("Saved a.txt"));
    assert!(saved.for_model.contains("can't be undone"));
}

#[test]
fn several_changes_go_back_and_forth_at_once() {
    let mut project = project(&[("a.txt", "one\r\ntwo\r\n")]);
    let first = write_file(&mut project, "a.txt", "1");
    let mut last = write_file(&mut project, "./a.txt", "2");
    assert_eq!(first.copy, last.copy);
    flip(&project, &mut last).unwrap();
    assert!(last.undone && project.read("a.txt") == "one\r\ntwo\r\n");
    flip(&project, &mut last).unwrap();
    assert!(!last.undone && project.read("a.txt") == "2\r\n");
}

#[test]
fn a_new_file_goes_away_and_comes_back() {
    let mut project = project(&[]);
    let mut undo = write_file(&mut project, "new/a.txt", "hello");
    assert!(undo.made_it());
    assert!(std::fs::read_dir(copies(&project))
        .unwrap()
        .next()
        .is_none());
    flip(&project, &mut undo).unwrap();
    assert!(!project.folder.join("new/a.txt").exists());
    // As after a restart.
    let saved = serde_json::to_string(&undo).unwrap();
    let mut undo: Undo = serde_json::from_str(&saved).unwrap();
    flip(&project, &mut undo).unwrap();
    assert_eq!(project.read("new/a.txt"), "hello\n");
}

#[test]
fn what_someone_else_wrote_stays() {
    let mut project = project(&[("a.txt", "old\n")]);
    let mut undo = write_file(&mut project, "a.txt", "model");
    std::fs::write(project.folder.join("a.txt"), "mine\n").unwrap();
    assert!(flip(&project, &mut undo).unwrap_err().contains("was modified again"));
    assert!(!undo.undone && project.read("a.txt") == "mine\n");
    // Changed again in the same answer: undoing goes back to what the user wrote.
    let mut later = write_file(&mut project, "a.txt", "model again");
    assert_ne!(undo.copy, later.copy);
    flip(&project, &mut later).unwrap();
    assert_eq!(project.read("a.txt"), "mine\n");
    std::fs::remove_file(project.folder.join("a.txt")).unwrap();
    assert!(flip(&project, &mut later).is_err() && !project.folder.join("a.txt").exists());
}

#[test]
fn answers_are_undone_from_the_newest() {
    let mut project = project(&[("a.txt", "0\n")]);
    let mut first = write_file(&mut project, "a.txt", "1");
    project.runner.new_question();
    let mut second = write_file(&mut project, "a.txt", "2");
    assert!(flip(&project, &mut first).is_err());
    flip(&project, &mut second).unwrap();
    assert_eq!(project.read("a.txt"), "1\n");
    flip(&project, &mut first).unwrap();
    assert_eq!(project.read("a.txt"), "0\n");
}

#[test]
fn nothing_happens_elsewhere_or_without_a_copy() {
    let mut project = project(&[("a.txt", "old\n")]);
    let mut undo = write_file(&mut project, "a.txt", "new");
    let other = project.around.join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("a.txt"), "new\n").unwrap();
    assert!(turn_in(Some(&copies(&project)), &mut undo, &other).unwrap_err().contains("a different folder"));
    forget(&copies(&project), &undo.copy);
    assert!(flip(&project, &mut undo).unwrap_err().contains("copy is gone"));
    assert_eq!(project.read("a.txt"), "new\n");
    // Already as it was, so only the chat has to say so.
    std::fs::write(project.folder.join("a.txt"), "old\n").unwrap();
    flip(&project, &mut undo).unwrap();
    assert!(undo.undone);
}

#[test]
fn old_and_too_many_copies_go() {
    let project = Project::new(&[]);
    let folder = copies(&project);
    let (old, new) = ("0000000000010000".to_owned(), crate::storage::new_id());
    let newest = crate::storage::new_id();
    for copy in [&old, &new, &newest] {
        write(&folder, copy, Side::Before, b"12345").unwrap();
    }
    std::fs::write(folder.join("note.txt"), "not ours").unwrap();
    assert!(!is_kept(&old) && is_kept(&new));
    let there = |copy: &str| folder.join(format!("{copy}.before")).exists();
    tidy_to(&folder, 100);
    assert!(!there(&old) && there(&new) && there(&newest));
    tidy_to(&folder, 7);
    assert!(!there(&new) && there(&newest) && folder.join("note.txt").exists());
    assert!(write(&folder, "../../bad", Side::Before, b"").is_err());
}
