use std::path::PathBuf;

use super::private::Private;
use super::{markdown, save, user_text};
use crate::app::{build, Chat, Contents};
use crate::files::File;
use crate::tools::{Activity, Call, State};
use crate::transcript::Message;

fn windows() -> Private {
    Private::new(Some(PathBuf::from(r"C:\Users\ann")), Some(PathBuf::from(r"C:\Users\ann\My game")))
}

fn ran(tool: &str, arguments: &[(&str, &str)], state: State) -> Activity {
    let arguments = arguments.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
    let call = Call::known(tool, arguments).unwrap();
    Activity { state, result: "SECRET RESULT".to_owned(), ..Activity::new(Ok(call)) }
}

fn said(text: &str) -> Message {
    Message { text: text.to_owned(), ..Message::default() }
}

#[test]
fn a_chat_reads_well_as_markdown() {
    let file = File { name: "notes.txt".to_owned(), text: "SECRET FILE".to_owned(), ..File::default() };
    let question = Message { files: vec![file], time: Some(1_797_939_720), ..Message::user("Fix it\n# please") };
    let look = Message {
        thinking: "SECRET THOUGHT".to_owned(),
        tools: vec![
            ran("read_file", &[("path", "src/main.rs")], State::Done),
            ran("write_file", &[("path", "a.txt"), ("content", "SECRET CONTENT")], State::Denied),
        ],
        ..said("I'll look.")
    };
    let done = said("Done:\n\n````md\n```rust\nlet x = 1;\n```\n````");
    let text = markdown::chat("Fix the <b> test", "28 Dec 2026", &[question, look, done, Message::user("Thanks")], &windows());
    let time = crate::clock::full(1_797_939_720);
    let expected = format!(
        "# Fix the \\<b> test\n\n*Saved from AnviLLM, 28 Dec 2026*\n\n## You · {time}\n\n- `notes.txt`\n\n\
         Fix it  \n\\# please\n\n## AnviLLM\n\nI'll look.\n\n- `Read src/main.rs`\n- `Not allowed to write a.txt`\n\n\
         Done:\n\n````md\n```rust\nlet x = 1;\n```\n````\n\n## You\n\nThanks\n"
    );
    assert_eq!(text, expected);
}

#[test]
fn skills_and_tools_of_other_programs_are_one_line_too() {
    let question = Message { files: vec![File::from_skill("three-js", "SECRET SKILL")], ..Message::user("A bell") };
    let tools = vec![ran("read_skill", &[("name", "three-js")], State::Done), ran("godot__run", &[("key", "SECRET")], State::Done)];
    let text = markdown::chat("x", "", &[question, Message { tools, ..said("") }], &Private::default());
    assert!(text.ends_with("- `Skill: three-js`\n\nA bell\n\n## AnviLLM\n\n- `Read the skill three-js`\n- `Used godot: run`\n"), "{text}");
}

#[test]
fn a_block_that_was_never_closed_ends_with_its_message() {
    let chat = [Message::user("a\n~~~~\nb"), said("Here:\n```rust\nfn main() {"), Message::user("Go on")];
    let text = markdown::chat("x", "", &chat, &Private::default());
    assert!(text.contains("```rust\nfn main() {\n```\n\n## You\n\nGo on"), "{text}");
    assert!(text.contains("~~~~\nb\n~~~~\n\n## AnviLLM"), "{text}");
}

#[test]
fn an_answer_of_thoughts_only_has_no_heading() {
    let thoughts = Message { thinking: "Hm".to_owned(), ..Message::default() };
    let text = markdown::chat("x", "", &[Message::user("a"), thoughts], &Private::default());
    assert!(!text.contains("## AnviLLM"));
}

#[test]
fn the_users_words_stay_as_they_were() {
    let markdown = user_text::as_markdown;
    assert_eq!(markdown("one\ntwo\n\nthree\n"), "one  \ntwo\n\nthree");
    assert_eq!(markdown("title\n---\n<div> and `<div>` 1 < 2"), "title  \n\\---  \n\\<div> and `<div>` 1 < 2");
    assert_eq!(markdown("see\n```\n# a <b>\n  c\n```\nend"), "see\n```\n# a <b>\n  c\n```\nend");
    let plain = user_text::plain;
    assert_eq!(plain("__init__"), "\\_\\_init\\_\\_");
    assert_eq!(
        (plain("> literal"), plain("- item"), plain("1. one"), plain("+ x")),
        ("\\> literal".to_owned(), "\\- item".to_owned(), "1\\. one".to_owned(), "\\+ x".to_owned())
    );
    assert_eq!(plain("a &lt; b"), "a \\&lt; b");
    assert_eq!(plain("`` `<b>` ``"), "`` `<b>` ``", "a valid code span is untouched");
    assert_eq!(plain("` <b>hello</b>"), "\\` \\<b>hello\\</b>", "a lone backtick doesn't hide markup");
    assert_eq!(markdown("    some_name = 1\n    C:\\Users\\a"), "    some_name = 1\n    C:\\Users\\a", "indented code stays as written");
    assert_eq!(markdown("`one\ntwo`"), "`one  \ntwo`", "a code span may go on to the next line");
    assert_eq!(markdown("`one\ntwo"), "\\`one  \ntwo", "an unmatched one still stays a letter");
    assert_eq!(markdown("`a_b\nc`"), "`a_b  \nc`", "the content of a multi-line code span stays as written");
}

#[test]
fn backticks_in_a_command_stay_in_its_line() {
    let call = ran("run_command", &[("argv", r#"["gcc", "a``b\nc"]"#)], State::Done);
    let text = markdown::chat("x", "", &[Message { tools: vec![call], ..said("") }], &Private::default());
    assert!(text.ends_with("- ``` Ran gcc a``b c ```\n"), "{text}");
}

#[test]
fn paths_do_not_say_who_the_user_is() {
    let private = windows();
    for (path, short) in [
        (r"C:\Users\ann\My game\src\a.rs", r"src\a.rs"),
        (r"C:\Users\ann\My game", "."),
        (r"c:/users/ANN/Documents", "~/Documents"),
        (r#"["-IC:\\Users\\ann\\inc"]"#, r#"["-I~\\inc"]"#),
        ("/c/Users/ann/x and /mnt/c/Users/ann/y", "~/x and ~/y"),
        (r"C:\Users\anna\x", r"C:\Users\anna\x"),
        (r"D:\games", r"D:\games"),
    ] {
        assert_eq!(private.shorten(path), short, "{path}");
    }
    let private = Private::new(Some("/home/ann".into()), Some("/home/ann/game".into()));
    for (path, short) in [
        ("/home/ann/game/src/a.rs", "src/a.rs"),
        ("cd /home/ann/game", "cd ."),
        ("/home/ann/gamer", "~/gamer"),
        ("-I/home/ann/inc /home/anna /mnt/home/ann", "-I~/inc /home/anna /mnt/home/ann"),
        ("a=/usr/bin:/home/ann/bin", "a=/usr/bin:~/bin"),
        ("/home/ann/game/../b", "../b"),
    ] {
        assert_eq!(private.shorten(path), short, "{path}");
    }
    // A folder around the user's own one doesn't uncover the name.
    assert_eq!(Private::new(Some("/home/ann".into()), Some("/home".into())).shorten("/home/ann/a"), "~/a");
    assert_eq!(Private::new(Some("/".into()), None).shorten("/etc"), "/etc");
    let unc = Private::new(Some(PathBuf::from(r"\\server\users\ann")), None);
    assert_eq!(unc.shorten(r"\\server\users\ann\project"), r"~\project");
    assert_eq!(unc.shorten(r"\\server\users\ann_backup"), r"\\server\users\ann_backup");
    assert_eq!(unc.shorten(r"\\server\users\ann-old\x"), r"\\server\users\ann-old\x");
    assert_eq!(Private::new(Some("/home/ann".into()), None).shorten("/home/ann.bak/x"), "/home/ann.bak/x");
}

#[test]
fn a_long_path_is_made_short_before_it_is_cut() {
    let private = Private::new(Some("/home/somebody".into()), None);
    let path = format!("{}/home/somebody/x", "a ".repeat(36));
    let text = markdown::chat("x", "", &[Message { tools: vec![ran("read_file", &[("path", &path)], State::Failed)], ..said("") }], &private);
    assert!(text.contains("~/x") && !text.contains("some"), "{text}");
}

#[test]
fn a_file_is_replaced_whole_and_nothing_is_left_beside_it() {
    let folder = std::env::temp_dir().join(format!("anvillm-save-{}", crate::storage::new_id()));
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("chat.md");
    std::fs::write(&file, "old").unwrap();
    assert_eq!(save(&file, "new å"), "Saved the chat as chat.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new å");
    // A folder of that name can't be replaced.
    let taken = folder.join("taken.md");
    std::fs::create_dir(&taken).unwrap();
    std::fs::write(taken.join("inside"), "").unwrap();
    assert!(save(&taken, "new").starts_with("The chat was not saved: "));
    assert!(save(&folder.join("gone").join("a.md"), "new").ends_with("the folder is no longer there"));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn another_chat_than_the_one_on_screen_is_read_from_the_disk() {
    let folder = std::env::temp_dir().join(format!("anvillm-save-{}", crate::storage::new_id()));
    let app = build(Default::default(), Contents::Examples { extra_chats: 0 });
    let app = &mut *app.borrow_mut();
    app.chats = vec![Chat::new(None), Chat::new(None)];
    assert!(app.chat_as_markdown(0).is_err() && app.chat_as_markdown(9).is_err());
    app.storage = Some(crate::storage::Storage::open(folder.clone()).unwrap().0);
    app.chats[1].title = "Hex game".to_owned();
    app.chats[1].messages = vec![Message::user("What is a hexagon?")];
    app.current = 1;
    app.save_chat();
    app.load_chat(0);
    app.current = 0;
    assert!(!app.chats[1].loaded);
    let (name, text) = app.chat_as_markdown(1).unwrap();
    assert_eq!(name, "Hex game.md");
    assert!(text.contains("What is a hexagon?"));
    assert!(!app.chats[1].loaded && app.chats[1].messages.is_empty());
    app.model.close();
    std::fs::remove_dir_all(&folder).unwrap();
}
