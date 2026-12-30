use super::*;
use crate::tools::{advance, lasting, needs_answer, offered as all, parse, Activity, Approvals, Call, Lasting, Line, Mode, Outcome, Progress, State, ToolRunner};
use std::path::Path;

fn wanted(name: &str, required: bool, text: bool) -> Wanted {
    let schema = if text { r#"{"type":"string"}"# } else { r#"{"type":"object"}"# }.to_owned();
    Wanted { name: name.to_owned(), required, description: "About it".to_owned(), schema, text }
}

fn blender() -> Offer {
    let parameters = vec![wanted("path", true, true), wanted("size", false, false)];
    Offer { name: "blender__add_cube".to_owned(), description: "Adds a cube.".to_owned(), parameters }
}

const CALL: &str = "<tool_call>\n<function=blender__add_cube>\n<parameter=path>\n/home/me/a b\n</parameter>\n<parameter=size>\n{\"x\": 5}\n</parameter>\n</function>\n</tool_call>";

fn call() -> Result<Call, String> {
    parse(CALL, true).calls.remove(0).map_err(|broken| broken.0)
}

#[test]
fn it_is_there_only_while_it_is_offered() {
    let own = all().count();
    assert!(call().is_err_and(|problem| problem.contains("no tool")));
    offer(vec![blender()]);
    assert_eq!(all().count(), own + 1);
    let found = call().unwrap();
    assert_eq!(serde_json::Value::from(found.values()), serde_json::json!({ "path": "/home/me/a b", "size": { "x": 5 } }));
    let before = found.tool;
    offer(vec![blender()]);
    assert!(std::ptr::eq(call().unwrap().tool, before), "the same tool takes no more memory");
    offer(Vec::new());
    assert!(call().is_err() && letters() == 0);
}

#[test]
fn the_model_reads_about_as_much_as_is_said() {
    let before = crate::engine::tools_json().len();
    assert!(!crate::engine::system().contains("program__tool"));
    offer(vec![blender()]);
    let json = crate::engine::tools_json();
    assert!(letters().abs_diff(json.len() - before) < 60, "{} and {}", letters(), json.len() - before);
    let list: serde_json::Value = serde_json::from_str(&json).unwrap();
    let last = &list.as_array().unwrap().last().unwrap()["function"];
    assert_eq!(last["parameters"]["properties"]["size"]["type"], "object");
    assert_eq!(last["parameters"]["required"], serde_json::json!(["path"]));
    assert!(crate::engine::system().contains("program__tool"));
}

#[test]
fn it_asks_every_time_except_in_yolo() {
    offer(vec![blender()]);
    let call = call().unwrap();
    let mut approvals = Approvals::default();
    approvals.allow_for_chat(&call);
    for (mode, runs) in [(Mode::Default, false), (Mode::Auto, false), (Mode::Yolo, true)] {
        approvals.mode = mode;
        assert_eq!(approvals.may_run(&call), runs, "{mode:?}");
    }
    assert_eq!(lasting(&call, false), Lasting::Never);
}

#[test]
fn a_saved_chat_still_says_what_ran() {
    let call = Call::known("gone__old_tool", Vec::new()).unwrap();
    let mut activity = Activity::new(Ok(call));
    activity.state = State::Done;
    assert_eq!(activity.label(), "Used gone: old_tool");
    assert!(activity.from_outside() && needs_answer(&[activity], "Text"));
    assert!(find("gone__old_tool").is_none(), "it can't be used again");
    assert!(Call::known("no_such_tool", Vec::new()).is_none());
}

#[test]
fn a_call_behind_a_closing_fence_counts_too() {
    let text = format!("```\ncode\n```{CALL}");
    offer(vec![blender()]);
    assert!(parse(&text, true).calls.remove(0).is_ok());
}

/// Every call is done at once.
struct AtOnce {
    worked: bool,
}

impl ToolRunner for AtOnce {
    fn preview(&mut self, _: &Call, _: &Path) -> Result<Vec<Line>, String> {
        Ok(Vec::new())
    }
    fn start(&mut self, _: &Call, _: &Path) {}
    fn poll(&mut self) -> Option<Outcome> {
        Some(Outcome {
            worked: self.worked,
            for_model: "Now change a.txt.".to_owned(),
            changes: Vec::new(),
            undo: None,
            undo_copy_failed: false,
        })
    }
    fn cancel(&mut self) -> Option<Outcome> {
        None
    }
}

fn own(tool: &str, name: &str, value: &str) -> Activity {
    Activity::new(Ok(Call::known(tool, vec![(name.to_owned(), value.to_owned())]).unwrap()))
}

/// Until all have ended or one asks. True when one asks.
fn asks(calls: &mut [Activity], approvals: &mut Approvals, worked: bool) -> bool {
    loop {
        match advance(calls, approvals, Some(Path::new("p")), &mut AtOnce { worked }) {
            Progress::Working => {}
            end => return end == Progress::Asking,
        }
    }
}

#[test]
fn everything_asks_as_soon_as_another_program_has_answered() {
    offer(vec![blender()]);
    let edit = || own("edit_file", "path", "a.txt");
    let npm = || own("run_command", "argv", r#"["npm", "test"]"#);
    // A call that the user has just allowed.
    let allowed = || Activity { state: State::Running, ..Activity::new(call().map_err(crate::tools::Broken)) };
    let auto = || {
        let mut approvals = Approvals::default();
        approvals.mode = Mode::Auto;
        approvals.allow_for_chat(npm().call.as_ref().unwrap());
        approvals
    };
    for worked in [true, false] {
        for next in [edit, npm] {
            let mut approvals = auto();
            assert!(!asks(&mut [next()], &mut approvals, worked), "nothing from outside yet");

            let mut both = [allowed(), next()];
            assert!(asks(&mut both, &mut approvals, worked), "in the same message");
            assert!(both[0].state.ended() && both[1].state == State::Asking);

            let mut approvals = auto();
            assert!(!asks(&mut [allowed()], &mut approvals, worked));
            assert!(asks(&mut [next()], &mut approvals, worked), "in the next round");

            approvals.mode = Mode::Yolo;
            assert!(!asks(&mut [allowed(), next()], &mut approvals, worked), "YOLO never asks");
        }
    }
}
