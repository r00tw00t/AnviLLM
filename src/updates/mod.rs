//! Is there a newer AnviLLM? This goes online only when the button in the settings is pressed. It
//! loads and installs nothing: the page with the newest version opens in the browser, if one wants.

mod ask;
#[cfg(test)]
mod tests;
mod version;

use slint::ComponentHandle;

use crate::{AppWindow, UpdateSettings};
use version::Version;

/// Where the newest finished version is described for programs. Test versions are left out there.
const NEWEST: &str = "https://api.github.com/repos/r00tw00t/AnviLLM/releases/latest";
/// The same for people. Always this page, never an address that came with the answer.
const PAGE: &str = "https://github.com/r00tw00t/AnviLLM/releases/latest";

/// What the settings say after a check.
#[derive(PartialEq, Debug)]
struct Outcome {
    title: String,
    about: String,
    /// There is something to get.
    newer: bool,
}

pub fn connect(ui: &AppWindow) {
    let settings = ui.global::<UpdateSettings>();
    settings.set_page(PAGE.into());
    let weak = ui.as_weak();
    settings.on_check(move || check(&weak.unwrap()));
}

fn check(ui: &AppWindow) {
    let settings = ui.global::<UpdateSettings>();
    if settings.get_checking() {
        return;
    }
    settings.set_checking(true);
    let weak = ui.as_weak();
    // The window must not wait for the internet.
    let thread = std::thread::Builder::new().name("updates".to_owned()).spawn(move || {
        let outcome = compare(env!("CARGO_PKG_VERSION"), ask::newest(NEWEST));
        let _ = weak.upgrade_in_event_loop(move |ui| show(&ui, outcome));
    });
    if thread.is_err() {
        show(ui, compare(env!("CARGO_PKG_VERSION"), Err("The computer is too busy. Try again.".to_owned())));
    }
}

fn show(ui: &AppWindow, outcome: Outcome) {
    let settings = ui.global::<UpdateSettings>();
    settings.set_title(outcome.title.into());
    settings.set_about(outcome.about.into());
    settings.set_newer(outcome.newer);
    settings.set_checking(false);
}

fn compare(mine: &str, newest: Result<Version, String>) -> Outcome {
    let (title, about, newer) = match (newest, Version::read(mine)) {
        (Err(problem), _) => ("Could not check".to_owned(), problem, false),
        (Ok(newest), Some(own)) if newest <= own => {
            let about = match newest == own {
                true => format!("AnviLLM {mine} is the latest version."),
                false => format!("You have {mine}. The latest version on GitHub is {newest}."),
            };
            ("You are up to date".to_owned(), about, false)
        }
        (Ok(newest), _) => {
            let about = format!("You have {mine}. The GitHub page has the release notes and the download.");
            (format!("AnviLLM {newest} is available"), about, true)
        }
    };
    Outcome { title, about, newer }
}
