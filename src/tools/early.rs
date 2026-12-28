//! A new file that can't be saved because it is there already is refused before its text is
//! written. A long file takes minutes, and all of it would be thrown away.

use std::path::Path;

use super::catalog::WRITE_FILE;
use super::parse::{without_frame, CLOSE, FUNCTION, FUNCTION_END, OPEN};
use super::{Activity, Call, State, ToolRunner};

const CONTENT: &str = "<parameter=content>";
/// The disk is only asked while the text has just begun, and not again for every word of it.
const JUST_BEGUN: usize = 300;

/// `open` is the end of `source`, a call that the model is still writing. When it can't work, it is
/// closed in `source` without its text and comes back as failed.
pub fn refuse(source: &mut String, open: &str, folder: &Path, runner: &mut dyn ToolRunner) -> Option<Activity> {
    let at = open.find(CONTENT).filter(|at| open.len() - at < JUST_BEGUN)?;
    let mut head = open[..at].trim().strip_prefix(FUNCTION)?.strip_prefix(WRITE_FILE)?.strip_prefix('>')?;
    let mut arguments = Vec::new();
    while let Some((_, rest)) = head.split_once("<parameter=") {
        let (name, rest) = rest.split_once('>')?;
        let (value, rest) = rest.split_once("</parameter>")?;
        arguments.push((name.to_owned(), without_frame(value).to_owned()));
        head = rest;
    }
    let reason = runner.refuses(&Call::known(WRITE_FILE, arguments.clone())?, folder)?;
    let start = source.len().checked_sub(open.len())?;
    let framed = source[..start].ends_with(OPEN);
    source.truncate(start + at);
    source.push_str(FUNCTION_END);
    if framed {
        source.push('\n');
        source.push_str(CLOSE);
    }
    let mut activity = Activity::new(Ok(Call::known(WRITE_FILE, arguments)?));
    activity.state = State::Failed;
    activity.result = reason;
    Some(activity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{parse, Line, Outcome};

    /// Refuses every call that has no mode, and counts how often it was asked.
    #[derive(Default)]
    struct Strict(usize);

    impl ToolRunner for Strict {
        fn preview(&mut self, _: &Call, _: &Path) -> Result<Vec<Line>, String> {
            unreachable!()
        }
        fn start(&mut self, _: &Call, _: &Path) {
            unreachable!()
        }
        fn poll(&mut self) -> Option<Outcome> {
            None
        }
        fn cancel(&mut self) -> Option<Outcome> {
            None
        }
        fn refuses(&mut self, call: &Call, _: &Path) -> Option<String> {
            self.0 += 1;
            assert_eq!(call.get("path"), Some("a.html"));
            call.get("mode").is_none().then(|| "It is there.".to_owned())
        }
    }

    fn write(source: &str, runner: &mut Strict) -> (String, Option<Activity>) {
        let mut source = source.to_owned();
        let open = parse(&source, false).open.unwrap();
        let refused = refuse(&mut source, &open, Path::new("p"), runner);
        (source, refused)
    }

    const PATH: &str = "<function=write_file>\n<parameter=path>\na.html\n</parameter>\n";

    #[test]
    fn stops_where_the_text_begins() {
        for (before, after) in [("Sure.\n\n<tool_call>\n", "</function>\n</tool_call>"), ("", "</function>")] {
            let head = format!("{before}{PATH}");
            assert!(write(&head, &mut Strict::default()).1.is_none(), "a mode may still come");
            let (source, refused) = write(&format!("{head}<parameter=content>\n<!DOCTYPE"), &mut Strict::default());
            assert_eq!(source, format!("{head}{after}"));
            let refused = refused.unwrap();
            assert!(refused.state == State::Failed && refused.result == "It is there.");
            assert_eq!(refused.label(), "Could not write a.html");
            assert!(parse(&source, true).open.is_none());
        }
    }

    #[test]
    fn a_name_is_asked_about_as_it_is() {
        struct Names;
        impl ToolRunner for Names {
            fn preview(&mut self, _: &Call, _: &Path) -> Result<Vec<Line>, String> {
                Ok(Vec::new())
            }
            fn start(&mut self, _: &Call, _: &Path) {}
            fn poll(&mut self) -> Option<Outcome> {
                None
            }
            fn cancel(&mut self) -> Option<Outcome> {
                None
            }
            fn refuses(&mut self, call: &Call, _: &Path) -> Option<String> {
                call.get("path").map(str::to_owned)
            }
        }
        let mut source = "<tool_call>\n<function=write_file>\n<parameter=path>\n a.html\n</parameter>\n<parameter=content>\nx".to_owned();
        let open = parse(&source, false).open.unwrap();
        assert_eq!(refuse(&mut source, &open, Path::new("p"), &mut Names).unwrap().result, " a.html");
    }

    #[test]
    fn everything_else_is_written_to_the_end() {
        let mut runner = Strict::default();
        let mode = "<parameter=mode>\nreplace\n</parameter>\n";
        assert!(write(&format!("<tool_call>\n{PATH}{mode}<parameter=content>\nx"), &mut runner).1.is_none());
        assert_eq!(runner.0, 1);
        let long = "x".repeat(JUST_BEGUN);
        assert!(write(&format!("<tool_call>\n{PATH}<parameter=content>\n{long}"), &mut runner).1.is_none());
        let edit = "<tool_call>\n<function=edit_file>\n<parameter=path>\na.html\n</parameter>\n<parameter=content>\n";
        assert!(write(edit, &mut runner).1.is_none());
        assert_eq!(runner.0, 1, "and nobody asks the disk about those");
    }
}
