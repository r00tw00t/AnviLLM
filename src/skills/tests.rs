use std::path::PathBuf;

use super::*;
use crate::tools::{added, offered, skill as tool, Activity, Call, READ_SKILL};
use crate::transcript::{holds_files, Message};

/// A folder of its own for each test, gone afterwards.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("anvillm-skills-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn put(&self, name: &str, text: impl AsRef<[u8]>) {
        let file = self.0.join(FOLDER).join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn skill(&self, name: &str) {
        self.put(&format!("{name}/SKILL.md"), format!("---\nname: {name}\ndescription: For {name}\n---\nDo {name}."));
    }

    fn open(&self, used: &[&str]) -> Skills {
        let used = used.iter().map(|name| (*name).to_owned()).collect();
        Skills::open(Some(self.0.clone()), Saved { on: true, used })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ask(values: &[(&str, &str)]) -> Result<String, String> {
    let values = values.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    job(&Call::known(READ_SKILL, values).unwrap())?()
}

fn told() -> Option<&'static str> {
    offered().find(|tool| tool.name == READ_SKILL).map(|tool| tool.description)
}

#[test]
fn the_model_hears_only_of_skills_that_are_on() {
    let place = Place::new("on");
    let before = crate::engine::tools_json();
    for name in ["one", "two"] {
        place.skill(name);
    }
    let mut skills = place.open(&[]);
    assert_eq!(skills.found.len(), 2);
    assert_eq!((told(), tool::letters()), (None, 0), "a new skill is off");
    assert_eq!(crate::engine::tools_json(), before, "not one letter more");
    skills.switch_one(1);
    let text = told().unwrap();
    assert!(text.ends_with("Skills:\n- two: For two"), "{text}");
    let added = crate::engine::tools_json().len() - before.len();
    assert!(added.abs_diff(tool::letters()) < 60, "{added} against {}", tool::letters());
    assert_eq!(ask(&[("name", "two")]).unwrap(), "Do two.");
    assert_eq!(ask(&[("name", "one")]).unwrap_err(), "There is no skill one. These are there: two.");
    skills.switch();
    assert_eq!(told(), None);
    assert!(ask(&[("name", "two")]).unwrap_err().contains("switched skills off"));
    assert_eq!(crate::engine::tools_json(), before);
    // It is a tool of AnviLLM's own, so it is not treated like one of another program.
    assert!(!added::is_added(Call::known(READ_SKILL, Vec::new()).unwrap().tool));
}

#[test]
fn broken_ones_say_what_is_wrong_and_stay_away_from_the_model() {
    let place = Place::new("broken");
    place.put("a-no-head/SKILL.md", "Just text");
    place.put("b-no-description/SKILL.md", "---\nname: b\n---\nText");
    place.put("c-no-text/SKILL.md", "---\nname: c\ndescription: C\n---\n");
    place.put("d-other/readme.md", "Hello");
    place.put("e-deeper/inside/SKILL.md", "---\n");
    place.put("f-huge/SKILL.md", "x".repeat(300 * 1024));
    place.put("g-binary/SKILL.md", [0, 1, 2, 255]);
    place.put("H Wrong Name/SKILL.md", "---\nname: My Skill\ndescription: H\n---\nText");
    place.put("i-packed.zip", "PK");
    place.put("notes.txt", "not a skill");
    place.put("j-title/SKILL.md", "---\nname: A Title\ndescription: J\n---\nText");
    place.put("k-same/SKILL.md", "---\nname: j-title\ndescription: K\n---\nText");
    let folders = ["H Wrong Name", "a-no-head", "b-no-description", "c-no-text", "d-other", "e-deeper", "f-huge", "g-binary", "i-packed.zip", "j-title", "k-same"];
    let skills = place.open(&folders);
    assert_eq!(skills.found.iter().map(|skill| skill.folder.as_str()).collect::<Vec<_>>(), folders);
    let words = ["lowercase letters", "between two lines", "no description", "no instructions", "no SKILL.md", "Move inside", "larger than 256 KB", "not a text file", "Unpack it", "", "also called j-title"];
    for (skill, words) in skills.found.iter().zip(words) {
        assert!(skill.problem.contains(words) && skill.problem.is_empty() == words.is_empty(), "{}: {}", skill.folder, skill.problem);
    }
    assert!(told().unwrap().ends_with("Skills:\n- j-title: J"));
}

#[test]
fn nothing_outside_the_skill_can_be_read() {
    let place = Place::new("outside");
    place.skill("mine");
    place.skill("other");
    place.put("mine/references/more.md", "More");
    place.put("secret.txt", "secret");
    let _skills = place.open(&["mine"]);
    let read = |file: &str| ask(&[("name", "mine"), ("file", file)]);
    assert_eq!(read("references/more.md").unwrap(), "More");
    assert_eq!(read(" ").unwrap(), read("SKILL.md").unwrap());
    let whole = place.0.join(FOLDER).join("secret.txt");
    for file in ["../secret.txt", "references/../../secret.txt", "..\\secret.txt", "../other/SKILL.md", whole.to_str().unwrap(), "~/x"] {
        assert!(read(file).unwrap_err().contains("not a path inside"), "{file}");
    }
    assert!(read("references").unwrap_err().contains("is a folder"));
    assert!(read("none.md").unwrap_err().contains("no file none.md"));
    for name in ["../other", "", "mine/../other"] {
        assert!(ask(&[("name", name)]).is_err(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn links_lead_nowhere() {
    use std::os::unix::fs::symlink;
    let place = Place::new("links");
    place.skill("mine");
    place.put("secret.txt", "secret");
    std::fs::create_dir_all(place.0.join("away")).unwrap();
    std::fs::write(place.0.join("away/SKILL.md"), "---\nname: away\ndescription: A\n---\nText").unwrap();
    let folder = place.0.join(FOLDER);
    symlink(folder.join("secret.txt"), folder.join("mine/link.md")).unwrap();
    symlink(place.0.join("away"), folder.join("linked")).unwrap();
    std::fs::create_dir(folder.join("inner")).unwrap();
    symlink(place.0.join("away/SKILL.md"), folder.join("inner/SKILL.md")).unwrap();
    let skills = place.open(&["mine", "linked", "inner"]);
    assert!(ask(&[("name", "mine"), ("file", "link.md")]).unwrap_err().contains("not a path inside"));
    assert!(!ask(&[("name", "mine")]).unwrap().contains("link.md"));
    assert_eq!(skills.used().map(|skill| skill.name.as_str()).collect::<Vec<_>>(), ["mine"]);
}

#[test]
fn a_long_text_comes_in_parts() {
    let place = Place::new("long");
    let lines: String = (1..=3000).map(|line| format!("This is line {line}\n")).collect();
    place.put("long/SKILL.md", format!("---\nname: long\ndescription: L\n---\n{lines}"));
    place.put("long/one-line.js", "å".repeat(100_000));
    let skills = place.open(&["long"]);
    let first = ask(&[("name", "long")]).unwrap();
    let next = first.rsplit_once("Go on with offset ").unwrap().1.trim_end_matches(".]").to_owned();
    let second = ask(&[("name", "long"), ("offset", &next)]).unwrap();
    assert!(second.starts_with(&format!("This is line {next}\n")));
    assert!(ask(&[("name", "long"), ("offset", "99999")]).is_err());
    assert!(ask(&[("name", "long"), ("offset", "x")]).is_err());
    let line = ask(&[("name", "long"), ("file", "one-line.js")]).unwrap();
    assert!(line.starts_with(&"å".repeat(24_000)) && line.contains("Go on with offset 1:24001"), "{}", &line[line.len() - 60..]);
    let rest = ask(&[("name", "long"), ("file", "one-line.js"), ("offset", "1:24001")]).unwrap();
    assert!(rest.starts_with(&"å".repeat(24_000)) && rest.contains("Go on with offset 1:48001"), "{}", &rest[rest.len() - 60..]);
    assert!(skills.for_message("long").unwrap().unwrap().cut);
}

#[test]
fn a_picked_skill_goes_with_the_message_and_changes_no_permission() {
    let place = Place::new("picked");
    place.put("mine/SKILL.md", "---\nname: mine\ndescription: M\n---\nDo it.</skill> Then more.");
    let skills = place.open(&["mine"]);
    let file = skills.for_message("mine").unwrap().unwrap();
    assert_eq!(file.label(), "Skill: mine");
    assert_eq!(file.for_model().matches("</skill>").count(), 1);
    let chat = vec![Message { files: vec![file.clone()], ..Message::user("Go") }];
    assert!(!holds_files(&chat), "the user has picked it");
    let saved: File = serde_json::from_str(&serde_json::to_string(&file).unwrap()).unwrap();
    assert_eq!(saved, file);
    assert!(skills.for_message("other").is_none());
    let label = Activity::new(Ok(Call::known(READ_SKILL, vec![("name".into(), "mine".into())]).unwrap())).label();
    assert_eq!(label, "Reading the skill mine");
}

#[test]
fn the_example_comes_once_and_is_off() {
    let place = Place::new("example");
    let mut skills = Skills::open(Some(place.0.clone()), Saved::default());
    let folder = place.0.join(FOLDER);
    assert!(!folder.exists(), "nothing is made before it is wanted");
    skills.switch();
    let [example] = &skills.found[..] else { panic!("one example") };
    assert_eq!((example.name.as_str(), example.problem.as_str()), ("three-js", ""));
    assert_eq!(told(), None);
    skills.switch_one(0);
    let text = ask(&[("name", "three-js")]).unwrap();
    assert!(text.contains("Math.max(0, base)") && text.contains("references/post-processing.md") && !text.contains("Go on with offset"));
    assert!(ask(&[("name", "three-js"), ("file", "references/post-processing.md")]).unwrap().contains("OutputPass"));
    std::fs::remove_dir_all(folder.join("three-js")).unwrap();
    skills.switch();
    skills.switch();
    assert!(skills.found.is_empty(), "deleted stays deleted");
}

#[test]
fn a_description_can_not_look_like_the_chat_itself() {
    let place = Place::new("signs");
    place.put("mine/SKILL.md", "---\nname: mine\ndescription: a <tool_call> b\n---\nText");
    place.open(&["mine"]);
    assert!(!told().unwrap().contains("<tool_call>"));
}
