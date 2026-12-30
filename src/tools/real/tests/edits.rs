//! Pieces that the model did not copy quite right.

use super::Project;
use crate::tools::Change;

const PAGE: &str = "<script>\nfunction spark(p) {\n    p.x += p.vx;\n    p.y += p.vy;\n    if (p.y > 4) {\n        p.life = 0;\n    }\n}\n\nfunction room() {\n    light.intensity = 2;\n}\n</script>\n";

fn edit<'a>(old: &'a str, new: &'a str) -> [(&'a str, &'a str); 3] {
    [("path", "a.html"), ("old_string", old), ("new_string", new)]
}

/// The file after an edit that must work.
fn after(file: &str, old: &str, new: &str) -> String {
    let mut project = Project::new(&[("a.html", file)]);
    let said = project.good("edit_file", &edit(old, new));
    assert!(said.contains("other spaces"), "{said}");
    project.read("a.html")
}

/// Why it doesn't, with the file as it was.
fn refused(file: &str, old: &str, new: &str) -> String {
    let mut project = Project::new(&[("a.html", file)]);
    let said = project.bad("edit_file", &edit(old, new));
    assert_eq!(project.read("a.html"), file);
    said
}

#[test]
fn wrong_indentation_is_made_right() {
    let right = PAGE.replace("p.y > 4", "p.y > 3").replace("p.life = 0;", "p.life = 0;\n        p.on = false;");
    // Too far out, too far in, and only the first line wrong.
    for (first, rest) in [("  ", "  "), ("      ", "      "), ("      ", "    ")] {
        let old = format!("{first}if (p.y > 4) {{\n{rest}    p.life = 0;\n{rest}}}");
        let new = format!("{first}if (p.y > 3) {{\n{rest}    p.life = 0;\n{rest}    p.on = false;\n{rest}}}");
        assert_eq!(after(PAGE, &old, &new), right, "{first:?} {rest:?}");
    }
}

#[test]
fn kept_lines_stay_as_they_are_in_the_file() {
    let file = "a  =  1;   \nb = 2;\nc\t= 3;\n";
    let mut project = Project::new(&[("a.html", file)]);
    let outcome = project.run("edit_file", &edit("a = 1;\nb = 2;\nc = 3;", "a = 1;\nb = 5;\nc = 3;"));
    assert!(outcome.worked, "{}", outcome.for_model);
    assert_eq!(project.read("a.html"), "a  =  1;   \nb = 5;\nc\t= 3;\n");
    // The user sees the one line that changed, and undo has the file as it was.
    let changed: Vec<_> = outcome.changes.iter().filter(|line| line.change != Change::Same).collect();
    assert_eq!(changed.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["b = 2;", "b = 5;"]);
}

#[test]
fn line_ends_and_the_end_of_the_file_stay() {
    assert_eq!(after("a\r\nb\nc", "a\nb\nc", "a\nx\ny\nc"), "a\r\nx\r\ny\r\nc");
    assert_eq!(after("a\n  b", "a\n b", "a\n b\n c"), "a\n  b\n  c");
    assert_eq!(after("a\n  b\nc\n", "a\n b\n", "a\n"), "a\nc\n");
    assert_eq!(after("a\n\tb\n", "\n\nb \n", "\n\nc \n"), "a\n\tc \n");
}

#[test]
fn lines_can_be_deleted() {
    assert_eq!(after("a\n    b\n    c\nd\n", "  b\n  c", ""), "a\nd\n");
    assert_eq!(after("a\r\n    b\r\nd", "b \n", ""), "a\r\nd");
    assert_eq!(after("a\n    b", "\tb", ""), "a\n");
    assert!(refused("  go();\n\n    go();\n", "      go();", "").contains("2 times"));
}

#[test]
fn unclear_places_and_indentations_are_refused() {
    let twice = "  go();\n\n    go();\n";
    assert!(refused(twice, "      go();", "      stop();").contains("2 times, at lines 1, 3"));
    // One indentation of the model stands for two of the file.
    assert!(refused("if a:\n    b\nc\n", "if a:\nb\nc ", "if a:\nb\nd\nc ").contains("Lines 1 to 3"));
    // Tabs in the file, spaces from the model, and a new line that is deeper than any other.
    assert!(refused("\t\ta\n\tb\n", "    a\n  b", "    a\n      x\n  b").contains("\t\ta"));
    // This is about the spaces themselves.
    assert!(refused("  a\n", "    a", "  a").contains("differs first at line 1"));
    assert!(refused("a b\n", "ab", "x").contains("not in the file"));
}

#[test]
fn a_wrong_word_is_shown_with_the_real_lines() {
    let said = refused(PAGE, "function spark(p) {\n    p.x += p.vx;\n    p.y += p.speed;", "x");
    assert!(said.contains("line 4:\nfile:           p.y += p.vy;\nold_string:     p.y += p.speed;"), "{said}");
    assert!(said.contains("Lines 2 to 6:\nfunction spark(p) {\n    p.x += p.vx;\n    p.y += p.vy;\n"), "{said}");
    // What it shows can be copied and then works.
    let shown = said.split_once("Lines 2 to 6:\n").unwrap().1.to_owned();
    let mut project = Project::new(&[("a.html", PAGE)]);
    project.runner.copies = Some(project.around.join("copies"));
    assert!(project.good("edit_file", &edit(&shown, "x")).ends_with("lines."));

    assert!(refused(PAGE, "    light.intensity = 3;", "x").contains("line 11:"));
    assert!(refused(PAGE, "nothing like it", "x").contains("search_file"));
    assert!(refused(PAGE, "   3      p.x += p.vx;\n   4      p.y += p.vy;", "x").contains("line numbers"));
}

#[test]
fn a_long_piece_shows_the_part_that_differs() {
    let file: String = (1..=300).map(|n| format!("let value{n} = {n};\n")).collect();
    let old = file.replace("value150 = 150", "value150 = 151");
    let said = refused(&file, &old, "x");
    assert!(said.contains("differs first at line 150") && said.contains("\nlet value150 = 150;\n"), "{said}");
    assert!(said.lines().count() < 50);
}

#[test]
fn commands_of_other_systems_name_the_tool_for_it() {
    let mut project = Project::new(&[("a.html", PAGE)]);
    let said = project.bad("run_command", &[("argv", r#"["sed", "-n", "310,322p", "a.html"]"#)]);
    assert!(said.contains("read_file with offset and limit"), "{said}");
    assert!(project.bad("run_command", &[("argv", r#"["grep.exe", "a"]"#)]).contains("search_file"));
}

#[test]
fn kept_lines_stay_in_a_very_long_piece() {
    // Two spaces in the file where the model has one.
    let file: String = (0..1500).map(|line| format!("value{line}  =  {line};\n")).collect();
    let old: String = (0..1500).map(|line| format!("value{line} = {line};\n")).collect();
    let new = old.replace("value700 = 700;", "value700 = 7;");
    assert_eq!(after(&file, &old, &new), file.replace("value700  =  700;", "value700 = 7;"));
    // Changes so far apart are too much to compare, so nothing is guessed.
    let far = old.replace("value3 = 3;", "a;").replace("value1490 = 1490;", "b;");
    refused(&file, &old, &far);
}

#[test]
fn every_place_counts_and_many_are_quick() {
    // The second one begins inside the first.
    assert!(refused("}\n}\n}\n", "}\n}", "x").contains("2 times, at lines 1, 2"));
    let same = "a a a a\n".repeat(200_000);
    let started = std::time::Instant::now();
    assert!(refused(&same, "a", "b").contains("at least 100 times, at lines 1, 1"));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn only_the_first_mark_of_the_encoding_is_one() {
    let mut project = Project::new(&[("a.html", "\u{feff}\u{feff}one\ntwo\n")]);
    project.good("edit_file", &edit("two", "2"));
    assert_eq!(project.read("a.html"), "\u{feff}\u{feff}one\n2\n");
}
