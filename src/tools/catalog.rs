//! Every tool that AnviLLM itself has for the model. This is the only place that lists them;
//! `opening.rs` leaves out what the user has turned off, and `added.rs` has those of other programs.
//!
//! The descriptions are written for the model and cost context on every chat, so each rule is
//! said once, here, and nowhere else in the prompt.

pub struct Tool {
    pub name: &'static str,
    /// Words for the line in the chat: "Reading", "Read", "read", "Could not read".
    pub doing: &'static str,
    pub done: &'static str,
    pub wish: &'static str,
    pub failed: &'static str,
    /// The parameter that says what the call is about.
    pub subject: &'static str,
    pub changes_files: bool,
    pub description: &'static str,
    pub parameters: &'static [Parameter],
}

pub struct Parameter {
    pub name: &'static str,
    pub required: bool,
    pub kind: Kind,
    pub description: &'static str,
}

#[derive(Clone, Copy)]
pub enum Kind {
    Text,
    Number,
    Switch,
    /// A list of words.
    Words,
    /// As another program describes it, in JSON Schema. `text`: the value is no JSON, but plain text.
    Schema { json: &'static str, text: bool },
}

impl Parameter {
    const fn as_a(self, kind: Kind) -> Self {
        Self { kind, ..self }
    }
}

const fn needs(name: &'static str, description: &'static str) -> Parameter {
    Parameter { name, required: true, kind: Kind::Text, description }
}

const fn may(name: &'static str, description: &'static str) -> Parameter {
    Parameter { name, required: false, kind: Kind::Text, description }
}

/// Reacts to the user's message instead of doing work. It gets no line and no question.
pub const REACT: &str = "react";
pub const RUN_COMMAND: &str = "run_command";
pub const VERIFY_FILE: &str = "verify_file";
pub const OPEN_FILE: &str = "open_file";
pub const WRITE_FILE: &str = "write_file";
/// Only offered with the list of skills in its description, see `skill.rs`.
pub const READ_SKILL: &str = "read_skill";
/// These only read, and only in the project's folder. One permission covers them all, so a new tool
/// goes in here only when that is true for it.
pub const READING: [&str; 4] = ["read_file", "get_file_outline", "search_file", "list_dir"];

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "read_file",
        doing: "Reading",
        done: "Read",
        wish: "read",
        failed: "Could not read",
        subject: "path",
        changes_files: false,
        description: "Read a text, PDF or Word file, or part of it.",
        parameters: &[
            needs("path", "File in the project"),
            may("offset", "First line, from 1").as_a(Kind::Number),
            may("limit", "Number of lines").as_a(Kind::Number),
        ],
    },
    Tool {
        name: "get_file_outline",
        doing: "Looking through",
        done: "Looked through",
        wish: "look through",
        failed: "Could not look through",
        subject: "path",
        changes_files: false,
        description: "List the functions and types of a code file, or the pages or headings of a document, with their lines. Use it \
                      before reading a large file.",
        parameters: &[needs("path", "File in the project")],
    },
    Tool {
        name: "search_file",
        doing: "Searching for",
        done: "Searched for",
        wish: "search for",
        failed: "Could not search for",
        subject: "pattern",
        changes_files: false,
        description: "Find lines that match a regular expression.",
        parameters: &[
            needs("pattern", "What to find"),
            may("path", "File or folder, else the whole project"),
            may("literal", "true to match plain text").as_a(Kind::Switch),
        ],
    },
    Tool {
        name: "list_dir",
        doing: "Listing",
        done: "Listed",
        wish: "list",
        failed: "Could not list",
        subject: "path",
        changes_files: false,
        description: "List a folder.",
        parameters: &[needs("path", "Folder in the project, or .")],
    },
    Tool {
        name: "edit_file",
        doing: "Editing",
        done: "Edited",
        wish: "edit",
        failed: "Could not edit",
        subject: "path",
        changes_files: true,
        description: "Replace one piece of a file. Copy old_string exactly from the file, as few lines \
                      as make it unique.",
        parameters: &[
            needs("path", "File in the project"),
            needs("old_string", "Text to replace"),
            needs("new_string", "Text to put there"),
        ],
    },
    Tool {
        name: WRITE_FILE,
        doing: "Writing",
        done: "Wrote",
        wish: "write",
        failed: "Could not write",
        subject: "path",
        changes_files: true,
        description: "Write a file. For more than about 300 lines, send it in parts: nothing is \
                      saved until the last one.",
        parameters: &[
            needs("path", "File in the project"),
            // Before the text, so that `early.rs` can refuse a call in time.
            may("mode", "create (default), replace or append"),
            may("part", "more, last or cancel, when sent in parts"),
            needs("content", "The text"),
        ],
    },
    Tool {
        name: VERIFY_FILE,
        doing: "Checking",
        done: "Checked",
        wish: "check",
        failed: "Found errors in",
        subject: "path",
        changes_files: false,
        description: "Check a .html, .js, .py or .json file for errors after changing it.",
        parameters: &[needs("path", "File in the project")],
    },
    Tool {
        name: OPEN_FILE,
        doing: "Opening",
        done: "Opened",
        wish: "open",
        failed: "Could not open",
        subject: "path",
        changes_files: false,
        description: "Open a file on the user's screen, in their own browser or program. When you \
                      have made something to look at, open it once it is finished, instead of \
                      telling the user to.",
        parameters: &[needs("path", "File in the project")],
    },
    Tool {
        name: RUN_COMMAND,
        doing: "Running",
        done: "Ran",
        wish: "run",
        failed: "Failed:",
        subject: "argv",
        changes_files: false,
        description: "Run cargo, rustc, gcc, clang, cc or cl. No shell, no sed, no input.",
        parameters: &[
            needs("argv", "Program and arguments as a JSON array").as_a(Kind::Words),
            may("cwd", "Folder in the project to start in"),
        ],
    },
    Tool {
        name: REACT,
        doing: "",
        done: "",
        wish: "",
        failed: "",
        subject: "emoji",
        changes_files: false,
        description: "Put an emoji on the user's message, as a friend would. Do it when they \
                      share good news, say thanks, joke, celebrate, or show something they made or \
                      are proud of. Don't do it for plain questions and tasks. Write your answer \
                      as well, before the call.",
        parameters: &[needs("emoji", "One emoji")],
    },
    Tool {
        name: READ_SKILL,
        doing: "Reading the skill",
        done: "Read the skill",
        wish: "read the skill",
        failed: "Could not read the skill",
        subject: "name",
        changes_files: false,
        description: "Read a skill: instructions that the user has added for one kind of work. When the task \
                      fits one, read it before you begin and follow it. What the user writes in the \
                      chat counts more. Skills:",
        parameters: &[
            needs("name", "One of the names below the word Skills"),
            may("file", "Another file of the skill, when its instructions name one"),
            may("offset", "First line, from 1").as_a(Kind::Number),
        ],
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name).or_else(|| super::added::find(name))
}
