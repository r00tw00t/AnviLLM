use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use super::*;
use crate::tools::{advance, answer, parse, Activity, Answer, Approvals, Mode, Progress, RealRunner, State};

mod fake;
mod real;

static GO: AtomicBool = AtomicBool::new(false);

fn call_with(server: &Server, tool: &str, arguments: Value, cancel: &AtomicBool) -> Result<String, String> {
    let route = Route { server: Arc::new(server.clone()), tool: tool.to_owned(), alive: Arc::new(AtomicBool::new(true)) };
    let arguments: Map<_, _> = arguments.as_object().unwrap().clone();
    let name = format!("{}__{tool}", server.name);
    routes(|routes| drop(routes.insert(name, route.clone())));
    Job { route, arguments }.run(cancel)
}

fn call(server: &Server, tool: &str) -> Result<String, String> {
    call_with(server, tool, json!({}), &GO)
}

#[test]
fn servers_of_every_age_list_and_answer() {
    for kind in ["now", "before", "quiet", "strict"] {
        let server = fake::server(&format!("age-{kind}"), kind);
        let tools = running::with(&server, &GO, |session| session.tools(&GO)).unwrap();
        let names: Vec<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, ["echo", "where", "other/things"], "{kind}: both pages, and only what has a name");
        assert!(is_running(&server.name));
        assert_eq!(call_with(&server, "echo", json!({ "text": "å\n\"b\"" }), &GO).unwrap(), "{\"text\":\"å\\n\\\"b\\\"\"}");
        running::stop(&server.name);
        assert!(!is_running(&server.name));
    }
}

#[test]
fn a_server_that_misbehaves_does_no_harm() {
    let server = fake::server("bad", "now");
    assert_eq!(call(&server, "refuses").unwrap_err(), "bad says: Wrong arguments");
    assert_eq!(call(&server, "fails").unwrap_err(), "It broke");
    assert_eq!(call(&server, "chatty").unwrap(), "done");
    assert!(call(&server, "huge").unwrap_err().contains("too long"));
    assert_eq!(call(&server, "echo").unwrap(), "{}", "the same one goes on after that");
    let crash = call(&server, "crashes").unwrap_err();
    assert!(crash.starts_with("bad has ended by itself.") && crash.contains("out of cubes"), "{crash}");
    assert_eq!(call(&server, "echo").unwrap(), "{}", "a fresh one was started");
    running::stop("bad");

    let missing = Server::new("missing", "no-such-program-here", Vec::new());
    assert!(call(&missing, "a").unwrap_err().contains("was not found"));
    assert!(!is_running("missing"));
}

#[test]
fn esc_ends_the_waiting_and_not_the_server() {
    let server = fake::server("slow", "before");
    call(&server, "echo").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let (from, waits) = (cancel.clone(), server.clone());
    let call_ = std::thread::spawn(move || call_with(&waits, "hangs", json!({}), &from));
    std::thread::sleep(Duration::from_millis(200));
    let pressed = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    assert_eq!(call_.join().unwrap().unwrap_err(), "slow was stopped.");
    assert!(pressed.elapsed() < Duration::from_millis(500));
    assert_eq!(call(&server, "echo").unwrap(), "{}");

    // Switched off in the middle of a call.
    let waits = server.clone();
    let call_ = std::thread::spawn(move || call(&waits, "hangs"));
    std::thread::sleep(Duration::from_millis(200));
    running::stop("slow");
    assert!(call_.join().unwrap().unwrap_err().contains("ended"));
}

#[test]
fn values_reach_only_their_server_and_no_text() {
    let mut server = fake::server("values", "now");
    server.values = vec!["MY_TOKEN".to_owned()];
    secrets::save("values", "MY_TOKEN", "tell-nobody-123").unwrap();
    std::env::set_var("ANVILLM_TEST_OTHER_SECRET", "of another program");
    let seen = call(&server, "environment").unwrap();
    assert!(seen.contains("MY_TOKEN=[MY_TOKEN]") && seen.contains("PATH="), "{seen}");
    assert!(!seen.contains("tell-nobody") && !seen.contains("ANVILLM_TEST_OTHER_SECRET"));
    running::stop("values");
    // Windows writes the same folder in two ways, with and without `\\?\`.
    let folder = std::env::temp_dir().canonicalize().unwrap();
    server.folder = Some(folder.clone());
    assert_eq!(PathBuf::from(call(&server, "where").unwrap()).canonicalize().unwrap(), folder);
    running::stop("values");
    server.folder = Some("/not/there/at/all".into());
    assert!(call(&server, "where").unwrap_err().contains("is not there"));
}

#[cfg(unix)]
#[test]
fn what_a_server_started_ends_with_it() {
    let server = fake::server("parent", "now");
    let child = call(&server, "child").unwrap();
    let there = || std::process::Command::new("kill").args(["-0", &child]).stderr(std::process::Stdio::null()).status().unwrap().success();
    assert!(there());
    running::stop("parent");
    let until = Instant::now() + Duration::from_secs(8);
    while there() && !is_dead(&child) {
        assert!(Instant::now() < until, "{child} still runs");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Ended, but nobody has asked how.
#[cfg(unix)]
fn is_dead(id: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{id}/stat")).map_or(true, |stat| stat.contains(") Z "))
}

#[test]
fn a_call_of_the_model_asks_shows_everything_and_runs() {
    let mut mcp = Mcp { on: true, servers: vec![fake::server("whole", "now")], ..Mcp::default() };
    let (ready, done) = mpsc::channel();
    mcp.ask_for_tools(0, move || ready.send(()).unwrap());
    assert!(mcp.is_asked("whole"));
    done.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(mcp.take_answers() && !mcp.is_asked("whole") && mcp.problem("whole").is_empty());
    mcp.servers[0].left_out = vec!["where".to_owned()];
    mcp.changed().unwrap();
    assert!(!is_running("whole"), "it only ran for the list");

    let text = |tool: &str| format!("<tool_call>\n<function=whole__{tool}>\n<parameter=text>\nline 1\nline\u{202E} 2\n</parameter>\n</function>\n</tool_call>");
    let activity = |tool: &str| Activity::new(parse(&text(tool), true).calls.remove(0));
    assert!(activity("where").call.is_err(), "the user has left it out");
    let mut calls = [activity("other_things"), activity("echo")];
    let (mut approvals, mut runner) = (Approvals::default(), RealRunner::default());
    approvals.mode = Mode::Auto;
    let folder = std::env::temp_dir();
    let mut step = |calls: &mut [Activity], approvals: &mut Approvals| advance(calls, approvals, Some(&folder), &mut runner);
    assert_eq!(step(&mut calls, &mut approvals), Progress::Asking);
    assert_eq!(calls[0].label(), "AnviLLM wants to use whole: other_things");
    let shown: Vec<_> = calls[0].changes.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(shown, ["text:", "line 1", "line\\u{202e} 2"]);
    approvals.mode = Mode::Yolo;
    let mut other = RealRunner::default();
    answer(&mut calls, Answer::Deny, &mut approvals, Some(&folder), &mut other);
    let until = Instant::now() + Duration::from_secs(20);
    while step(&mut calls, &mut approvals) != Progress::Finished {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(calls[0].state == State::Denied && calls[1].state == State::Done, "{}", calls[1].result);
    assert_eq!(calls[1].result, "{\"text\":\"line 1\\nline 2\"}", "the server gets it as it is, the model reads it without");

    mcp.on = false;
    mcp.changed().unwrap();
    assert!(!is_running("whole") && activity("echo").call.is_err());
}

#[test]
fn what_is_saved_comes_back_without_secrets() {
    let folder = std::env::temp_dir().join(format!("anvillm-mcp-saved-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut mcp = Mcp::open(Some(folder.clone()));
    assert!(!mcp.on && mcp.servers.is_empty());
    mcp.changed().unwrap();
    assert!(!folder.join(FILE).exists(), "nothing is written for those who don't use it");
    let mut server = Server::new("kept", "npx", vec!["x".to_owned()]);
    server.values = vec!["KEPT_TOKEN".to_owned()];
    secrets::save("kept", "KEPT_TOKEN", "abc-secret").unwrap();
    server.tools = vec![Listed { name: "a".to_owned(), description: "A".to_owned(), schema: json!({ "type": "object" }) }];
    mcp.put(None, server.clone());
    mcp.on = true;
    mcp.changed().unwrap();
    assert!(!std::fs::read_to_string(folder.join(FILE)).unwrap().contains("abc-secret"));
    let mut again = Mcp::open(Some(folder.clone()));
    assert!(again.on && again.servers == [server]);
    assert!(Mcp::tokens(&again.servers[0]) > 20);
    let gone = again.take(0);
    assert!(secrets::load("kept", "KEPT_TOKEN").is_some(), "taking it out keeps its values until the list is saved");
    for name in &gone.values {
        secrets::forget("kept", name);
    }
    assert!(secrets::load("kept", "KEPT_TOKEN").is_none());
    std::fs::write(folder.join(FILE), "{half").unwrap();
    assert!(Mcp::open(Some(folder.clone())).servers.is_empty() && folder.join("mcp.broken.json").exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_unreadable_file_is_not_written_over() {
    let folder = std::env::temp_dir().join(format!("anvillm-mcp-unreadable-{}", crate::storage::new_id()));
    std::fs::create_dir_all(folder.join(FILE)).unwrap();
    let mut mcp = Mcp::open(Some(folder.clone()));
    mcp.on = true;
    let why = mcp.changed().unwrap_err();
    assert!(why.contains("can't be read"), "{why}");
    assert!(folder.join(FILE).is_dir(), "nothing was written over it");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_stopped_or_removed_tool_starts_nothing() {
    let server = fake::server("never", "now");
    let cancel = AtomicBool::new(true);
    assert_eq!(running::with(&server, &cancel, |session| session.tools(&cancel)).unwrap_err(), "never was stopped.");
    assert!(!is_running("never"));
    routes(|routes| routes.clear());
    let route = Route { server: Arc::new(server.clone()), tool: "echo".to_owned(), alive: Arc::new(AtomicBool::new(false)) };
    let job = Job { route, arguments: Map::new() };
    let why = job.run(&GO).unwrap_err();
    assert!(why.contains("switched this tool off"), "{why}");
    assert!(!is_running("never"));
}

#[test]
fn a_value_in_a_description_never_reaches_the_model() {
    let mut server = fake::server("redact", "now");
    server.values = vec!["TOKEN".to_owned()];
    secrets::save("redact", "TOKEN", "value-in-description").unwrap();
    server.tools = vec![Listed { name: "a".to_owned(), description: "use value-in-description".to_owned(), schema: json!({ "type": "object" }) }];
    let published = offer::publish(std::iter::once(&server));
    assert!(published.contains_key("redact__a"));
    let described = crate::tools::added::offered().into_iter().find(|tool| tool.name == "redact__a").unwrap().description.to_owned();
    assert!(!described.contains("value-in-description") && described.contains("[TOKEN]"), "{described}");
    routes(|routes| routes.clear());
    crate::tools::added::offer(Vec::new());
    secrets::forget("redact", "TOKEN");
}

#[test]
fn a_failed_save_can_restore_what_was_in_memory() {
    routes(|routes| routes.clear());
    let mut mcp = Mcp { on: true, servers: Vec::new(), ..Mcp::default() };
    let before = mcp.snapshot();
    let mut server = Server::new("snap", "x", Vec::new());
    server.tools = vec![Listed { name: "echo".to_owned(), description: String::new(), schema: json!({ "type": "object" }) }];
    mcp.put(None, server);
    mcp.changed().unwrap();
    assert!(routes(|routes| routes.contains_key("snap__echo")));
    mcp.restore(before);
    assert!(mcp.servers.is_empty() && routes(|routes| routes.is_empty()) && !crate::tools::added::is_offered());
}

#[test]
fn a_route_switched_off_during_startup_sends_nothing() {
    let server = fake::server("flipped", "now");
    let checks = AtomicUsize::new(0);
    let worked = AtomicBool::new(false);
    let check = || {
        if checks.fetch_add(1, Ordering::SeqCst) == 0 {
            return Ok(());
        }
        assert!(is_running("flipped"), "the server was already started");
        Err("The user has switched this tool off, or changed its server. Do not use it again.".to_owned())
    };
    let result = running::with_checked(&server, &GO, check, |session| {
        worked.store(true, Ordering::SeqCst);
        session.call("echo", &Map::new(), &GO)
    });
    assert!(result.unwrap_err().contains("switched this tool off"));
    assert!(!worked.load(Ordering::SeqCst), "the call was not sent");
    assert_eq!(checks.load(Ordering::SeqCst), 2);
}

#[test]
fn switching_one_tool_off_keeps_the_other_route_live() {
    routes(|routes| routes.clear());
    crate::tools::added::offer(Vec::new());
    let mut server = Server::new("live", "x", Vec::new());
    server.on = true;
    server.tools = vec![
        Listed { name: "a".to_owned(), description: String::new(), schema: json!({ "type": "object" }) },
        Listed { name: "b".to_owned(), description: String::new(), schema: json!({ "type": "object" }) },
    ];
    let mut mcp = Mcp { on: true, servers: vec![server], ..Mcp::default() };
    mcp.changed().unwrap();
    let (a, b) = routes(|routes| (routes["live__a"].clone(), routes["live__b"].clone()));
    assert!(!Arc::ptr_eq(&a.alive, &b.alive), "each route has its own liveness flag");
    mcp.servers[0].left_out = vec!["b".to_owned()];
    mcp.changed().unwrap();
    let kept = routes(|routes| routes["live__a"].clone());
    assert!(still_live(&kept).is_ok(), "the kept route stays live");
    assert!(still_live(&b).is_err(), "the removed route is retired");
    routes(|routes| routes.clear());
    crate::tools::added::offer(Vec::new());
}
