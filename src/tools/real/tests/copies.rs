//! A file can be saved even when its undo copy can't.

use super::*;
use crate::storage::{ChatLine, Storage};
use crate::transcript::Message;
use crate::undoing;

#[test]
fn a_saved_edit_without_an_undo_copy_says_so_even_after_reopening_the_chat() {
    let mut project = Project::new(&[("a.txt", "one\n"), ("b.txt", "two\n")]);
    let (storage, _) = Storage::open(project.around.join("storage")).unwrap();
    let mut approvals = Approvals::default();
    approvals.mode = Mode::Yolo;
    let edit = |path, old| {
        let args = [("path", path), ("old_string", old), ("new_string", "new")];
        Activity::new(Ok(Project::call("edit_file", &args)))
    };
    let mut tools = vec![edit("a.txt", "one"), edit("b.txt", "two")];
    // Only the second save has nowhere to put its copy.
    let blocked = project.around.join("blocked");
    std::fs::write(&blocked, "a file instead of a directory").unwrap();
    for (tool, copies) in tools.iter_mut().zip([storage.copies(), blocked]) {
        project.runner.copies = Some(copies);
        let calls = std::slice::from_mut(tool);
        while advance(
            calls,
            &mut approvals,
            Some(&project.folder),
            &mut project.runner,
        ) == Progress::Working
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(tool.state, State::Done);
        assert!(!tool.changes.is_empty());
    }
    assert_eq!(project.read("b.txt"), "new\n");
    let chat = [
        Message::user("Go"),
        Message {
            tools,
            ..Message::default()
        },
    ];
    let check = |chat: &[Message]| {
        let tools = &chat[1].tools;
        assert!(!tools[0].label().contains("undo"));
        assert_eq!(tools[1].label(), "Edited b.txt · can't undo (no copy)");
        assert!(tools[1].result.starts_with("Saved b.txt"));
        assert!(tools[1].result.contains("can't be undone"));
        assert!(tools[1].undo.is_none());
        let files = undoing::files(chat, 1);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].label, "a.txt");
    };
    check(&chat);
    let line = ChatLine {
        id: "c1".to_owned(),
        title: "Go".to_owned(),
        project: None,
        shared: None,
    };
    storage.save_chat(line, &chat).unwrap();
    check(&storage.load_chat("c1").unwrap());
}

#[test]
fn a_new_file_is_saved_with_a_warning_when_copy_storage_is_blocked() {
    let mut project = Project::new(&[]);
    let blocked = project.around.join("blocked");
    std::fs::write(&blocked, "a file instead of a directory").unwrap();
    project.runner.copies = Some(blocked);
    let saved = project.run("write_file", &[("path", "new.txt"), ("content", "text")]);
    assert!(saved.worked && !saved.changes.is_empty());
    assert_eq!(project.read("new.txt"), "text\n");
    assert!(saved.undo_copy_failed && saved.undo.is_none());
    assert!(saved.for_model.starts_with("Saved new.txt"));
    assert!(saved.for_model.contains("can't be undone"));
}

#[test]
fn only_the_part_that_saves_the_file_can_warn_about_undo() {
    let mut project = Project::new(&[]);
    let part = |which| [("path", "a.txt"), ("content", "one"), ("part", which)];
    let first = project.run("write_file", &part("more"));
    assert!(first.worked && first.undo.is_none() && !first.undo_copy_failed);
    let last = project.run("write_file", &part("last"));
    assert!(last.worked && last.undo_copy_failed);
    assert_eq!(project.read("a.txt"), "one\none\n");
}

#[test]
fn a_failed_save_only_reports_the_save_error() {
    let mut project = Project::new(&[]);
    let call = Project::call("write_file", &[("path", "new.txt"), ("content", "text")]);
    let change = plan(&call, &project.folder, None).unwrap();
    std::fs::create_dir(project.folder.join("new.txt")).unwrap();
    project.runner.save(change);
    let result = project.wait();
    assert!(!result.worked && result.undo.is_none() && !result.undo_copy_failed);
    assert!(result.for_model.contains("was not saved"));
    assert!(!result.for_model.contains("can't be undone"));
}
