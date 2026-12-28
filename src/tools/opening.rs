//! Whether the model may open what it has made, and which files that is about.

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

use super::catalog::{Tool, OPEN_FILE, READ_SKILL, TOOLS};
use super::{added, skill};

/// Only files that are looked at. Everything else could run when it is opened, so the user is
/// asked each time.
const LOOKED_AT: [&str; 11] = ["html", "htm", "svg", "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "txt"];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Opening {
    /// By itself, once the whole answer is finished.
    Auto,
    /// At once, after the user has allowed it.
    Ask,
    /// The model doesn't hear about it. Nothing opens before the user has chosen that.
    #[default]
    Off,
}

impl Opening {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Ask, Self::Off];

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ask => "Ask",
            Self::Off => "Off",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }

    fn offers(self) -> impl Iterator<Item = &'static Tool> {
        TOOLS.iter().filter(move |tool| match tool.name {
            OPEN_FILE => self != Self::Off,
            // It comes with its list, from `skill.rs`.
            READ_SKILL => false,
            _ => true,
        })
    }
}

/// The place in [`Opening::ALL`]. Asked on the window's thread, the model's and those of the tools.
static PICKED: AtomicU8 = AtomicU8::new(Opening::Off as u8);

pub fn opening() -> Opening {
    Opening::ALL[usize::from(PICKED.load(Ordering::Relaxed))]
}

pub fn set_opening(opening: Opening) {
    PICKED.store(opening as u8, Ordering::Relaxed);
}

/// The file waits for the end of the answer, and `src/results.rs` opens it then.
pub fn opens_later(path: &str) -> bool {
    opening() == Opening::Auto && is_looked_at(path)
}

/// The tools that the model hears about.
pub fn offered() -> impl Iterator<Item = &'static Tool> {
    opening().offers().chain(skill::offered()).chain(added::offered())
}

pub fn is_looked_at(path: &str) -> bool {
    let ending = Path::new(path).extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| LOOKED_AT.contains(&ending.to_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_only_hears_of_it_when_it_is_on() {
        assert_eq!((opening(), Opening::default()), (Opening::Off, Opening::Off), "until the user has chosen");
        for one in Opening::ALL {
            assert_eq!(Opening::named(one.name()), Some(one));
            assert_eq!(Opening::ALL[one as usize], one);
            assert_eq!(one.offers().any(|tool| tool.name == OPEN_FILE), one != Opening::Off);
        }
    }

    #[test]
    fn nothing_that_runs_is_only_looked_at() {
        for name in ["solar-system.html", "a/A.HTM", "b.c.png", "poem.txt"] {
            assert!(is_looked_at(name), "{name}");
        }
        for name in [
            "a.exe", "a.bat", "a.cmd", "a.ps1", "a.vbs", "a.js", "a.hta", "a.lnk", "a.url", "a.msi", "a.reg",
            "a.scr", "a.sh", "a.py", "a.desktop", "a.html.exe", "html", ".html", "a", "a.rs", "a.html ", "",
        ] {
            assert!(!is_looked_at(name), "{name}");
        }
    }
}
