//! Loading the hidden browser while the window is used, and what the settings say about it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use super::browser::{self, Doing, Kept};
use super::look::find;
use crate::app::{App, Shared};
use crate::storage::Storage;
use crate::{AppWindow, ResultSettings};

/// In the folder with the chats, beside them.
pub const FOLDER: &str = "hidden-browser";

#[derive(Clone, Copy)]
struct Now {
    doing: Doing,
    percent: u64,
}

pub struct Getting {
    stop: Arc<AtomicBool>,
    now: Arc<Mutex<Now>>,
    end: Arc<Mutex<Option<Result<(), String>>>>,
}

/// What the settings show.
#[derive(Default, PartialEq, Debug)]
pub struct Line {
    pub about: String,
    /// The words on the button, or none.
    pub button: String,
    pub can_remove: bool,
}

fn folder() -> Option<PathBuf> {
    Storage::default_folder().map(|folder| folder.join(FOLDER))
}

/// The browser that is used, if it is there.
pub fn program() -> Option<PathBuf> {
    let own = || match browser::kept(&folder()?, &browser::ours()) {
        Kept::Ready(program) | Kept::Older(program) => Some(program),
        _ => None,
    };
    find::for_tests().or_else(|| if browser::FITS { own() } else { None })
}

/// The button: load it, or stop loading.
pub fn press(ui: &AppWindow, app: &Shared) {
    let page_check = &mut app.borrow_mut().page_check;
    if let Some(getting) = &page_check.getting {
        return getting.stop.store(true, Ordering::Relaxed);
    }
    let Some(folder) = folder().filter(|_| browser::FITS) else { return };
    page_check.problem.clear();
    let getting = Getting {
        stop: Arc::default(),
        now: Arc::new(Mutex::new(Now { doing: Doing::Loading, percent: 0 })),
        end: Arc::default(),
    };
    let (stop, now, end) = (getting.stop.clone(), getting.now.clone(), getting.end.clone());
    page_check.getting = Some(getting);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let moved = || drop(weak.upgrade_in_event_loop(|ui| ui.global::<ResultSettings>().invoke_browser_moved()));
        let source = browser::ours();
        let result = browser::get(&folder, &source, &mut |doing, bytes| {
            let percent = bytes * 100 / source.bytes;
            let mut now = now.lock().unwrap_or_else(|broken| broken.into_inner());
            if now.doing != doing || now.percent != percent {
                *now = Now { doing, percent };
                moved();
            }
            !stop.load(Ordering::Relaxed)
        });
        *end.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(result);
        moved();
    });
}

/// The user doesn't want to keep it.
pub fn remove(app: &Shared) {
    let page_check = &mut app.borrow_mut().page_check;
    if page_check.getting.is_some() {
        return;
    }
    page_check.problem = match folder().map(|folder| browser::remove(&folder)) {
        Some(Err(problem)) => problem,
        _ => String::new(),
    };
}

impl App {
    /// Whether it is through, and what the settings say now.
    pub fn browser_line(&mut self) -> (Line, String) {
        let page_check = &mut self.page_check;
        let ended = page_check.getting.as_ref().and_then(|getting| getting.end.lock().unwrap_or_else(|broken| broken.into_inner()).take());
        if let Some(result) = ended {
            page_check.getting = None;
            // Whoever stopped it knows.
            page_check.problem = result.err().filter(|problem| problem != browser::STOPPED).unwrap_or_default();
        }
        let now = page_check.getting.as_ref().map(|getting| *getting.now.lock().unwrap_or_else(|broken| broken.into_inner()));
        let source = browser::ours();
        let kept = folder().map_or(Kept::Nothing, |folder| browser::kept(&folder, &source));
        (line(browser::FITS, now, &kept, source.bytes), page_check.problem.clone())
    }
}

fn line(fits: bool, now: Option<Now>, kept: &Kept, bytes: u64) -> Line {
    const WHAT: &str = "A small Chromium that only opens the model's pages. Windows blocks its access to the internet and your files.";
    let size = bytes / 1_000_000;
    if !fits {
        return Line { about: "Only available on Windows so far.".to_owned(), ..Line::default() };
    }
    if let Some(now) = now {
        let about = match now.doing {
            Doing::Loading => format!("Downloading, {}% of {size} MB", now.percent),
            Doing::Checking => "Verifying the download".to_owned(),
            Doing::Unpacking => "Unpacking".to_owned(),
        };
        return Line { about, button: "Stop".to_owned(), can_remove: false };
    }
    let (about, button) = match kept {
        Kept::Nothing => (format!("{WHAT} The check needs it. It is downloaded once from Google's Chromium server, {size} MB."), format!("Download {size} MB")),
        Kept::Part(have) => (format!("{} of {size} MB downloaded.", have / 1_000_000), "Resume".to_owned()),
        Kept::Older(_) => (format!("{WHAT} A newer version is available, {size} MB."), "Update".to_owned()),
        Kept::Ready(_) => (format!("{WHAT} It is installed."), String::new()),
    };
    Line { about, button, can_remove: *kept != Kept::Nothing }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_what_can_be_done() {
        let now = |doing| Some(Now { doing, percent: 41 });
        let line = |now, kept| line(true, now, &kept, 130_120_919);
        let nothing = line(None, Kept::Nothing);
        assert!(nothing.button == "Download 130 MB" && !nothing.can_remove && nothing.about.contains("needs it"));
        assert_eq!(line(now(Doing::Loading), Kept::Part(9)).about, "Downloading, 41% of 130 MB");
        assert_eq!(line(now(Doing::Loading), Kept::Part(9)).button, "Stop");
        assert_eq!(line(None, Kept::Part(60_000_000)).button, "Resume");
        assert_eq!(line(None, Kept::Older(PathBuf::new())).button, "Update");
        let ready = line(None, Kept::Ready(PathBuf::new()));
        assert!(ready.button.is_empty() && ready.can_remove);
        assert!(super::line(false, None, &Kept::Nothing, 1).button.is_empty(), "nothing to load on other systems");
    }
}
