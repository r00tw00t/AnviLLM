//! Which commands may run at all, with permission or without.
//!
//! This keeps honest mistakes and simple tricks away. It is no wall: `cargo test` runs whatever
//! code is in the project, and rustc runs macros that it built before. So Auto asks before each of them.

use super::{inside, instead::instead, joined};
use crate::tools::hidden::is_hidden;

/// Compilers and cargo. No shells and no interpreters, which would run any text as a program.
const PROGRAMS: [&str; 6] = ["cargo", "rustc", "gcc", "clang", "cc", "cl"];
/// The rest installs or publishes things, needs a password, or starts other programs.
const CARGO: [&str; 21] = [
    "build", "b", "check", "c", "clippy", "test", "t", "run", "r", "bench", "fmt", "doc", "clean", "new",
    "init", "add", "remove", "update", "tree", "metadata", "fix",
];
/// Starts of arguments that load code or choose other programs, in small letters.
const REFUSED: [&str; 26] = [
    "@", "--config", "-z", "-wl,", "-xlinker", "-clink", "--extern", "-specs", "-fplugin", "-fpass-plugin",
    "-xclang", "-load", "-shared", "--ld-path", "-fuse-ld", "-wrapper", "--codegen=link", "--crate-type=",
    // The long names of `-B`, `-Xlinker`, `-shared` and `-specs`.
    "--prefix", "--for-linker", "--shared", "--specs",
    // Clang's own way to load code, choose its parts, or act as `cl`.
    "-plugin", "-add-plugin", "-ccc-", "--driver-mode",
];
/// The same for Microsoft's compiler, which takes `-` for `/` as well: options for the linker, results
/// that can load code, code for the compiler itself, and other files in place of its own parts.
const REFUSED_BY_CL: [&str; 7] = ["link", "ld", "ln", "analyze:plugin", "b1", "b2", "bx"];
const LONGEST: usize = 512;

pub fn check(words: &[String]) -> Result<(), String> {
    let Some((program, arguments)) = words.split_first() else {
        return Err("argv is empty.".to_owned());
    };
    if words.iter().map(|word| word.len() + 1).sum::<usize>() > LONGEST {
        return Err("The command is too long for the user to check.".to_owned());
    }
    let program = &plain_name(program);
    if let Some(reason) = refused_program(program) {
        return Err(reason);
    }
    let arguments = &joined::apart(program, arguments);
    for (at, argument) in arguments.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| arguments[at].as_str());
        if let Some(reason) = problem(program, argument, before) {
            return Err(format!("The argument {argument} can't be used: {reason}."));
        }
    }
    match program.as_str() {
        "cargo" => check_cargo(arguments),
        _ => Ok(()),
    }
}

/// Why this program never runs, or `None` for one that may.
pub fn refused_program(program: &str) -> Option<String> {
    let program = &plain_name(program);
    let refused = !PROGRAMS.contains(&program.as_str());
    refused.then(|| format!("{program} can't be run. These can: {}.{}", PROGRAMS.join(", "), instead(program)))
}

/// `CL.EXE` as `cl`.
pub fn plain_name(program: &str) -> String {
    let program = program.to_lowercase();
    program.strip_suffix(".exe").unwrap_or(&program).to_owned()
}

fn problem(program: &str, argument: &str, before: Option<&str>) -> Option<&'static str> {
    let small = argument.to_lowercase();
    if argument.chars().any(is_hidden) {
        return Some("it has invisible letters");
    }
    // `-B` changes where gcc looks for its parts, but `-b` is harmless.
    let option = small.strip_prefix(['/', '-']).filter(|_| program == "cl");
    let by_cl = option.is_some_and(|option| REFUSED_BY_CL.iter().any(|start| option.starts_with(start)));
    if by_cl || argument.starts_with("-B") || REFUSED.iter().any(|start| small.starts_with(start)) {
        return Some("it can load code or start another program");
    }
    match before {
        Some("-C" | "--codegen") if small.starts_with("link") => {
            return Some("it can start another program");
        }
        Some("--crate-type") if !["bin", "lib", "rlib"].contains(&small.as_str()) => {
            return Some("this kind of result can load code");
        }
        _ => {}
    }
    inside::problem(program, argument)
}

fn check_cargo(arguments: &[String]) -> Result<(), String> {
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--color" => {
                arguments.next();
            }
            "-C" => return Err("Use cwd instead of -C.".to_owned()),
            // A question about cargo itself.
            _ if argument.starts_with(['-', '+']) => {}
            name if CARGO.contains(&name) => return Ok(()),
            name => return Err(format!("cargo {name} can't be used.")),
        }
    }
    Ok(())
}
