//! The window for adding or changing a cloud model. The connection to its form is in
//! `ui/cloud_settings.slint`.

use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use super::address::Address;
use super::key::{self, Key};
use super::service::{is_command_code, Service};
use super::picking::{self, Checked, Form};
use super::use_model;
use crate::app::{Shared, Timers};
use crate::connecting::{on, Handles};
use crate::{menus, settings, AppWindow, CloudSettings};

pub fn connect(ui: &AppWindow, app: &Shared, timers: &Rc<Timers>) {
    let handles = Handles { ui, app, timers };
    let to = &handles;
    on!(to.CloudSettings.on_address_edited, |ui, app, timers| address_edited(&ui, &app));
    on!(to.CloudSettings.on_model_edited, |ui, app, timers| picking::list(&ui, &app));
    on!(to.CloudSettings.on_find, |ui, app, timers| picking::find(&ui, &app, false));
    on!(to.CloudSettings.on_found_ready, |ui, app, timers| {
        if picking::found(&ui, &app) {
            save(&ui, &app, &timers);
        }
    });
    on!(to.CloudSettings.on_pick, |ui, app, timers, at| picking::pick(&ui, &app, at as usize));
    on!(to.CloudSettings.on_save, |ui, app, timers| save(&ui, &app, &timers));
    on!(to.CloudSettings.on_cancel, |ui, app, timers| close(&ui, &app));
}

pub fn open(ui: &AppWindow, app: &Shared, at: Option<usize>) {
    if app.borrow().busy {
        menus::say(ui, app, "Wait for the answer or stop it before you change the model");
        return;
    }
    let service = {
        let app = &mut *app.borrow_mut();
        let known = at.and_then(|at| app.cloud.services.get(at));
        // A new one starts empty: no service is the usual one.
        let service = known.cloned().unwrap_or_else(|| Service::new("", ""));
        app.cloud.form = Some(Form::new(at));
        service
    };
    let form = ui.global::<CloudSettings>();
    form.set_known(at.is_some());
    form.set_address(service.address.as_str().into());
    form.set_key(SharedString::new());
    form.set_key_keeper(key::keeper().unwrap_or_default().into());
    form.set_model(service.model.as_str().into());
    form.set_pictures(service.pictures);
    form.set_private(service.private);
    form.set_asking(false);
    address_edited(ui, app);
    picking::list(ui, app);
    form.set_shown(true);
}

pub fn close(ui: &AppWindow, app: &Shared) {
    app.borrow_mut().cloud.form = None;
    let form = ui.global::<CloudSettings>();
    // The key stays nowhere but in its store.
    form.set_key(SharedString::new());
    form.set_shown(false);
    ui.invoke_focus_input();
}

pub(super) fn say(ui: &AppWindow, text: &str) {
    ui.global::<CloudSettings>().set_message(text.into());
}

fn address_edited(ui: &AppWindow, app: &Shared) {
    let form = ui.global::<CloudSettings>();
    let address = form.get_address();
    form.set_has_key(Address::read(&address).ok().is_some_and(|address| key::has(&address)));
    form.set_can_be_private(is_command_code(&address));
    form.set_here(Address::read(&address).is_ok_and(|address| address.is_here()));
    // Another service has other models, and an answer that is on its way is not about this one.
    if let Some(form) = &mut app.borrow_mut().cloud.form {
        *form = Form::new(form.at);
    }
    form.set_asking(false);
    say(ui, "");
    picking::list(ui, app);
}

/// What the fields say.
pub(super) fn written(ui: &AppWindow) -> Service {
    let form = ui.global::<CloudSettings>();
    let mut service = Service::new(form.get_address().trim(), form.get_model().trim());
    service.pictures = form.get_pictures();
    service.private = form.get_private();
    service
}

/// The key in its field, or else the one that was saved for this address.
pub(super) fn key_for(ui: &AppWindow, address: &Address) -> Result<Option<Key>, String> {
    let typed = ui.global::<CloudSettings>().get_key();
    match typed.trim() {
        "" => Ok(key::load(address)),
        typed => Key::read(typed).map(Some),
    }
}

fn save(ui: &AppWindow, app: &Shared, timers: &Rc<Timers>) {
    let mut service = written(ui);
    let saved = service.place().and_then(|address| {
        let typed = !ui.global::<CloudSettings>().get_key().trim().is_empty();
        match typed {
            true => key_for(ui, &address)?.map_or(Ok(()), |key| key::save(&address, &key)),
            false if !address.is_here() && !key::has(&address) => Err("Enter your API key first".to_owned()),
            false => Ok(()),
        }
    });
    if let Err(problem) = saved {
        ui.global::<CloudSettings>().set_key_keeper(key::keeper().unwrap_or_default().into());
        return say(ui, &problem);
    }
    match picking::check(app, &service) {
        Checked::Good(id) => service.model = id,
        Checked::Ask => return picking::find(ui, app, true),
        Checked::Unknown => {
            let text = format!("{} has no chat model called \"{}\". Pick one from the list", service.host(), service.model);
            say(ui, &text);
            return picking::list(ui, app);
        }
    }
    let at = {
        let app = &mut *app.borrow_mut();
        let Some(form) = &app.cloud.form else {
            return;
        };
        let same = |other: &&Service| other.address == service.address && other.model == service.model;
        // How much fits is only known from the list, or from the last time.
        if let Some(about) = form.models.iter().find(same).or(app.cloud.services.iter().find(same)) {
            service.context = about.context;
            service.name = about.name.clone();
        }
        let at = form.at.or(app.cloud.services.iter().position(|other| same(&other)));
        let at = match at.filter(|&at| at < app.cloud.services.len()) {
            Some(at) => {
                app.cloud.services[at] = service;
                at
            }
            None => {
                app.cloud.services.push(service);
                app.cloud.services.len() - 1
            }
        };
        app.save_list();
        at
    };
    close(ui, app);
    // Start it anew, with what has just changed.
    app.borrow_mut().cloud.active = None;
    use_model(ui, app, timers, Some(at));
    settings::refresh(ui, app);
}

/// Take the model off the list. The key goes when nothing else needs it.
pub fn delete(ui: &AppWindow, app: &Shared, timers: &Rc<Timers>, at: usize) {
    if at >= app.borrow().cloud.services.len() {
        return;
    }
    if app.borrow().cloud.active == Some(at) {
        use_model(ui, app, timers, None);
    }
    let service = {
        let app = &mut *app.borrow_mut();
        let service = app.cloud.services.remove(at);
        // The one in use has moved up.
        app.cloud.active = app.cloud.active.map(|active| active - usize::from(active > at));
        app.save_list();
        service
    };
    if let Ok(address) = service.place() {
        let others = |other: &Service| other.place().is_ok_and(|other| other.origin() == address.origin());
        if !app.borrow().cloud.services.iter().any(others) {
            key::forget(&address);
        }
    }
    menus::say(ui, app, &format!("{} was deleted", service.name));
    settings::refresh(ui, app);
}
