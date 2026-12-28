//! What happens to the user's things when AnviLLM is uninstalled. "Uninstall AnviLLM" in the Start
//! menu starts this program with `--uninstall`. It looks at what there is and opens the page of
//! the installer that asks (`installer/uninstall.ps1`). For what gets a tick there, the installer
//! starts this program with `--delete-saved`, before it takes the program away.
//!
//! Windows' own settings and an update never come through here, so they delete nothing.

mod chats;
mod found;
mod models;
mod place;
mod settings;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use crate::{cloud, only_one, problem};
use place::Places;

const ASK: &str = "--uninstall";
const DELETE: &str = "--delete-saved";

/// Where the user finds the keys when they could not be deleted.
const KEYS: &str = if cfg!(windows) {
    "The saved API keys: in Windows Credential Manager, under Windows Credentials, all that start with AnviLLM/"
} else {
    "The saved API keys: in your desktop's keyring, all that start with AnviLLM"
};

/// The boxes on the page, by the words that the installer uses for them.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Chats,
    Settings,
    Models,
}

impl Kind {
    fn named(word: &str) -> Option<Self> {
        match word {
            "chats" => Some(Self::Chats),
            "settings" => Some(Self::Settings),
            "models" => Some(Self::Models),
            _ => None,
        }
    }
}

/// `true` when that is what the program was started for, and it has nothing else to do.
pub fn done_if_asked() -> bool {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let work = match words.first().map(String::as_str) {
        Some(ASK) => ask,
        Some(DELETE) => delete_saved,
        _ => return false,
    };
    if let Err(what) = Places::here().and_then(|places| work(&places, &words[1..])) {
        problem::tell(&what);
    }
    true
}

/// Opens the page that asks, with what is there. The word is Windows Installer's number for AnviLLM.
fn ask(places: &Places, words: &[String]) -> Result<(), String> {
    let code = words.first().filter(|code| is_code(code)).ok_or("Uninstall AnviLLM in Windows, under Settings, Apps, Installed apps.")?;
    if only_one::hold(&places.saved).is_none() {
        return Err("AnviLLM is still open. Close it, then start Uninstall AnviLLM again.".to_owned());
    }
    // Looking has made the folder if it wasn't there.
    place::remove_if_empty(&places.saved);
    let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default().join("System32");
    let mut installer = std::process::Command::new(system.join("msiexec.exe"));
    installer.arg("/i").arg(code);
    for (name, text) in found::all(places) {
        property(&mut installer, name, &text);
    }
    installer.spawn().map(drop).map_err(|error| format!("The installer could not be opened: {error}"))
}

/// Windows Installer wants the quotes around the value only.
fn property(command: &mut std::process::Command, name: &str, text: &str) {
    let word = format!("{name}=\"{}\"", text.replace('"', ""));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(command, word);
    #[cfg(not(windows))]
    command.arg(word);
}

/// Like {12345678-1234-1234-1234-123456789ABC}.
fn is_code(word: &str) -> bool {
    let inside = word.strip_prefix('{').and_then(|rest| rest.strip_suffix('}'));
    inside.is_some_and(|text| text.len() == 36 && text.bytes().all(|sign| sign.is_ascii_hexdigit() || sign == b'-'))
}

/// The keys are not in a folder but in Windows' own store, which no test may touch.
fn delete_saved(places: &Places, words: &[String]) -> Result<(), String> {
    delete(places, words, cloud::forget_all_keys)
}

/// Deletes the kinds that got a tick, and nothing without one. The keys go with the settings.
fn delete(places: &Places, words: &[String], forget_keys: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let kinds: Vec<Kind> = words.iter().filter_map(|word| Kind::named(word)).collect();
    if kinds.is_empty() {
        return Ok(());
    }
    let Some(held) = only_one::hold(&places.saved) else {
        return Err("AnviLLM is still open, so nothing was deleted: your chats, settings, saved API keys and models are still there.".to_owned());
    };
    if !held.for_sure() {
        return Err(format!(
            "Nothing was deleted, because AnviLLM could not find out whether it is still open: {} can't be used.",
            places.saved.join("window.lock").display()
        ));
    }
    let mut left = Vec::new();
    if kinds.contains(&Kind::Models) {
        left.extend(models::delete(places));
    }
    if kinds.contains(&Kind::Chats) {
        left.extend(chats::delete(places));
    }
    if kinds.contains(&Kind::Settings) {
        left.extend(settings::delete(places));
        left.extend(forget_keys().err().map(|error| format!("{KEYS} ({error})")));
    }
    drop(held);
    place::tidy_up(places);
    if left.is_empty() {
        return Ok(());
    }
    Err(format!("These could not be deleted. You can delete them yourself:\n\n{}", left.join("\n")))
}
