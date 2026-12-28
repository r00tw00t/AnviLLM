//! Opens a page in a hidden browser and says what is wrong with it. Nothing here knows about the
//! window or the model, so `tools/page-check` can try it alone.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::json;

use crate::base64;
use guard::Guard;
use session::Session;
pub use session::Problem;
pub use start::{Browser, DRAWING, SIZE};
#[cfg(windows)]
#[allow(unused_imports)] // For `tools/page-check`.
pub use start::ERRORS;

mod compare;
#[cfg(windows)]
pub mod container;
mod files;
pub mod find;
mod guard;
mod heard;
mod library;
mod nan;
mod pipe;
#[cfg(windows)]
pub mod program;
mod sender;
mod session;
mod start;

const START: Duration = Duration::from_secs(20);
const LOAD: Duration = Duration::from_secs(8);
/// A page that still answers after this has no script without an end.
const ANSWER: Duration = Duration::from_secs(3);
/// After loading, before the first and the second picture.
const SETTLE: Duration = Duration::from_secs(1);
const BETWEEN: Duration = Duration::from_secs(2);
/// A heavy 3D page needs seconds for one picture on the processor.
const DRAW: Duration = Duration::from_secs(12);
/// The picture is 768 x 480: small text can just be read, and it costs the model about 360 tokens.
const SCALE: f32 = 0.6;

#[derive(Clone, Default, Debug)]
pub struct Seen {
    pub errors: Vec<String>,
    /// Without these from the internet the page can't be judged.
    pub missed: Vec<String>,
    /// Pictures and letters that would come from the internet or from outside the project.
    pub left_out: Vec<String>,
    /// A PNG file. `None` when it wasn't wanted, or when there are errors.
    pub picture: Option<Vec<u8>>,
    /// Two pictures with some time in between are not the same.
    pub moves: bool,
    /// Nearly everything has one colour.
    pub empty: bool,
    /// Its three.js is another one, with other light.
    pub other_light: bool,
    pub no_3d: bool,
    /// Files of the project that the page wants and that didn't fit through the pipe.
    pub too_large: Vec<String>,
}

/// Opens `page`, which may load files from `folder`. It takes seconds.
pub fn look(program: &Path, page: &Path, folder: &Path, picture: bool, stop: &AtomicBool) -> Result<Seen, Problem> {
    let other = |problem| Problem::Other(problem);
    let guard = Guard::new(folder, page).map_err(|error| other(format!("the page can't be read ({error})")))?;
    let (_browser, ends) = Browser::start(program, DRAWING).map_err(other)?;
    look_with(&mut Session::new(ends, guard, stop), picture)
}

/// The same with a browser that has been started. For `tools/page-check`.
#[allow(dead_code)]
pub fn look_in(ends: pipe::Ends, page: &Path, folder: &Path, stop: &AtomicBool) -> Result<Seen, Problem> {
    let guard = Guard::new(folder, page).map_err(|error| Problem::Other(error.to_string()))?;
    look_with(&mut Session::new(ends, guard, stop), true)
}

fn look_with(session: &mut Session, picture: bool) -> Result<Seen, Problem> {
    session.ask("", "Browser.setDownloadBehavior", json!({ "behavior": "deny" }), START)?;
    // Without the user's Windows account or anything that is kept.
    let private = session.ask("", "Target.createBrowserContext", json!({}), START)?;
    let private = &private["browserContextId"];
    session.ask("", "Browser.setDownloadBehavior", json!({ "behavior": "deny", "browserContextId": private }), START)?;
    let tab = session.ask("", "Target.createTarget", json!({ "url": "about:blank", "browserContextId": private }), START)?;
    let tab = session.ask("", "Target.attachToTarget", json!({ "targetId": tab["targetId"], "flatten": true }), START)?;
    let tab = tab["sessionId"].as_str().unwrap_or_default().to_owned();
    // Nothing is opened before the guard stands.
    let guarded = session.watch(&tab)?;
    session.answer(guarded, START)?;
    let size = json!({ "width": SIZE.0, "height": SIZE.1, "deviceScaleFactor": 1, "mobile": false });
    session.ask(&tab, "Emulation.setDeviceMetricsOverride", size, START)?;

    // The blank page has loaded too.
    session.heard.loaded = false;
    let address = session.guard.address();
    session.tell(&tab, "Page.navigate", json!({ "url": address }))?;
    let loaded = session.wait(LOAD, |heard| heard.loaded)?;
    session.wait(SETTLE, |_| false)?;
    let mut seen = Seen::default();
    if (!loaded || picture) && hangs(session, &tab)? {
        return Ok(finish(session, seen));
    }
    // Errors come first. Whoever reads them needs no picture.
    if picture && session.heard.errors.is_empty() && session.guard.missed.is_empty() && !session.heard.no_3d {
        let first = take_picture(session, &tab)?;
        session.wait(BETWEEN, |_| false)?;
        let second = take_picture(session, &tab)?;
        if let (Some(before), Some(after)) = (compare::open(&first), compare::open(&second)) {
            seen.moves = compare::moves(&before, &after);
            seen.empty = compare::is_empty(&after);
        }
        seen.picture = Some(second);
    } else {
        session.wait(BETWEEN, |_| false)?;
    }
    if !hangs(session, &tab)? {
        nan::explain(session, &tab);
    }
    Ok(finish(session, seen))
}

/// A script without an end is held, to see where it is.
fn hangs(session: &mut Session, tab: &str) -> Result<bool, Problem> {
    match session.ask(tab, "Runtime.evaluate", json!({ "expression": "1" }), ANSWER) {
        Err(Problem::Slow(_)) => {}
        Err(problem) => return Err(problem),
        Ok(_) => return Ok(false),
    }
    session.holding = true;
    session.tell(tab, "Debugger.pause", json!({}))?;
    if !session.wait(ANSWER, |heard| heard.held_at.is_some())? {
        // It is only slow.
        return Err(Problem::Slow("Debugger.pause".to_owned()));
    }
    let place = session.heard.held_at.take().unwrap_or_default();
    session.heard.errors.push(format!("The script never lets go of the page, so it hangs. It was at {place}"));
    Ok(true)
}

fn take_picture(session: &mut Session, tab: &str) -> Result<Vec<u8>, Problem> {
    let part = json!({ "x": 0, "y": 0, "width": SIZE.0, "height": SIZE.1, "scale": SCALE });
    let answer = session.ask(tab, "Page.captureScreenshot", json!({ "format": "png", "clip": part }), DRAW)?;
    let picture = answer["data"].as_str().and_then(base64::read);
    picture.ok_or_else(|| Problem::Other("the browser returned no screenshot".to_owned()))
}

fn finish(session: &mut Session, seen: Seen) -> Seen {
    let (heard, guard) = (&mut session.heard, &mut session.guard);
    let mut missed = std::mem::take(&mut guard.missed);
    if heard.wanted_line && missed.is_empty() {
        missed.push("a live connection".to_owned());
    }
    let errors = std::mem::take(&mut heard.errors);
    let picture = seen.picture.filter(|_| errors.is_empty() && missed.is_empty() && !heard.no_3d);
    let left_out = std::mem::take(&mut guard.left_out);
    let too_large = std::mem::take(&mut heard.too_large);
    Seen { errors, missed, left_out, picture, other_light: guard.other_light, no_3d: heard.no_3d, too_large, ..seen }
}

#[cfg(test)]
mod tests;
