//! From nothing to a model that answers: suggests one that runs on this computer, loads it and
//! sets everything for it. Connects the pages in `ui/setup.slint`. Nothing goes online before
//! "Download" is pressed.

mod awake;
mod card;
mod configure;
mod disk;
mod fetch;
mod fit;
mod folder;
mod made_up;
pub mod models;
mod pace;
mod pieces;
mod progress;
mod whole;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::computer::Computer;
use crate::from_strata::cores::physical_cores;
use crate::options::Options;
use crate::{child, Offer, Page, Setup, TuneWindow};
use fetch::Ended;
use models::{List, Model};

struct Choices {
    list: List,
    /// The best one first.
    offers: Vec<Model>,
    folder: PathBuf,
}

/// Whether AnviLLM has a model whose file is there.
pub fn has_model() -> bool {
    Options::read().is_ok_and(|options| options.path("model").is_some_and(|file| file.is_file()))
}

pub fn connect(ui: &TuneWindow, stop: &Arc<AtomicBool>) {
    let choices = Rc::new(RefCell::new(None));
    let view = ui.global::<Setup>();
    let (weak, all) = (ui.as_weak(), choices.clone());
    view.on_open(move || open(&weak.unwrap(), &all));
    let (weak, all) = (ui.as_weak(), choices.clone());
    view.on_choose(move |_| look_at_folder(&weak.unwrap(), &all));
    let (weak, all) = (ui.as_weak(), choices.clone());
    view.on_change_folder(move || change_folder(&weak.unwrap(), &all));
    let (weak, all, flag) = (ui.as_weak(), choices, stop.clone());
    view.on_download(move || download(&weak.unwrap(), &all, &flag));
}

type Shared = Rc<RefCell<Option<Choices>>>;

/// Looks at the computer and shows what fits.
fn open(ui: &TuneWindow, all: &Shared) {
    ui.set_note("".into());
    let simulated = child::is_simulated();
    let computer = if simulated { Computer::made_up() } else { Computer::this() };
    let view = ui.global::<Setup>();
    view.set_computer(computer.in_short().into());
    let mut all_choices = all.borrow_mut();
    let choices = all_choices.get_or_insert_with(|| {
        let list = if simulated { made_up::serve(made_up::Speed::Slow).0 } else { List::built_in() };
        Choices { list, offers: Vec::new(), folder: PathBuf::new() }
    });
    ui.set_page(Page::Suggest);
    let found = fit::suggest(&choices.list.models, &computer).map(|found| found.into_iter().cloned().collect::<Vec<_>>());
    match found {
        Ok(offers) => choices.offers = offers,
        Err(why) => return view.set_problem(why.into()),
    }
    ui.set_note(fit::note(&choices.offers[0], &computer).into());
    if choices.folder.as_os_str().is_empty() {
        let (list, best) = (&choices.list, &choices.offers[0]);
        let enough = |folder: &Path| fetch::has_room(fetch::missing(list, best, folder), folder).is_ok();
        choices.folder = if simulated { std::env::temp_dir().join("AnviLLM models") } else { disk::suggested(enough) };
    }
    let shown = choices.list.shown;
    let offers = choices.offers.iter().enumerate().map(|(at, model)| Offer {
        name: model.name.as_str().into(),
        version: model.version.as_str().into(),
        size: format!("{:.0} GB", model.bytes() as f64 * shown / 1e9).into(),
        best: at == 0,
    });
    view.set_offers(ModelRc::new(VecModel::from_iter(offers)));
    view.set_chosen(0);
    drop(all_choices);
    look_at_folder(ui, all);
}

/// Shows the folder, and whether the chosen model has room there.
fn look_at_folder(ui: &TuneWindow, all: &Shared) {
    let (view, choices) = (ui.global::<Setup>(), all.borrow());
    let Some((choices, model)) = choices.as_ref().and_then(|all| Some((all, all.offers.get(view.get_chosen() as usize)?))) else {
        return;
    };
    let folder = &choices.folder;
    view.set_folder(folder.to_string_lossy().as_ref().into());
    let all_bytes = model.bytes();
    let missing = fetch::missing(&choices.list, model, folder);
    let room = fetch::has_room(missing, folder);
    view.set_enough_room(room.is_ok());
    let slow = "This drive is a hard disk, which makes answers slow. An SSD is much better.";
    view.set_folder_note(match room {
        Err(problem) => problem.into(),
        Ok(()) if disk::is_slow(folder) => slow.into(),
        Ok(()) if missing == 0 => "It is already downloaded and only has to be verified.".into(),
        Ok(()) if missing < all_bytes => format!("{}% is already downloaded. It resumes from there.", (all_bytes - missing) * 100 / all_bytes).into(),
        Ok(()) => "".into(),
    });
}

fn change_folder(ui: &TuneWindow, all: &Shared) {
    match folder::ask(ui) {
        Ok(Some(folder)) => {
            if let Some(choices) = all.borrow_mut().as_mut() {
                choices.folder = folder;
            }
            look_at_folder(ui, all);
        }
        Ok(None) => {}
        Err(problem) => ui.set_note(problem.into()),
    }
}

fn download(ui: &TuneWindow, all: &Shared, stop: &Arc<AtomicBool>) {
    let view = ui.global::<Setup>();
    let Some((list, model, folder)) = all.borrow().as_ref().and_then(|all| {
        let model = all.offers.get(view.get_chosen() as usize)?;
        Some((all.list.clone(), model.clone(), all.folder.clone()))
    }) else {
        return;
    };
    stop.store(false, Ordering::Relaxed);
    ui.set_note("".into());
    view.set_stopping(false);
    view.set_part(0.0);
    view.set_step("Getting ready".into());
    view.set_amount("".into());
    ui.set_page(Page::Loading);
    let (weak, stop) = (ui.as_weak(), stop.clone());
    std::thread::spawn(move || {
        let _awake = awake::Awake::new();
        let mut shown = progress::Progress::new(weak.clone(), &list, &model);
        let ended = fetch::model(&list, &model, &folder, crate::downloads::notes().as_deref(), &mut |doing, done| {
            shown.tell(doing, done);
            !stop.load(Ordering::Relaxed)
        });
        let ended = ended.and_then(|()| configure::set_up(&model, &folder, physical_cores()).map_err(Ended::Problem));
        let _ = weak.upgrade_in_event_loop(move |ui| finish(&ui, ended));
    });
}

fn finish(ui: &TuneWindow, ended: Result<(), Ended>) {
    match ended {
        Ok(()) => {
            ui.set_has_model(true);
            ui.set_tuned(crate::saved::is_tuned());
            ui.set_page(Page::Ready);
        }
        Err(ended) => {
            // Counts again what is there.
            ui.global::<Setup>().invoke_choose(0);
            ui.set_page(Page::Suggest);
            ui.set_note(match ended {
                // The page says how much is there.
                Ended::Stopped => "".into(),
                Ended::Problem(problem) => problem.into(),
            });
        }
    }
}
