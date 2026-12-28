//! The settings of the program. This is only the frame; every section is a file of its own, here
//! and in `ui/settings/`.

mod advanced;
mod appearance;
mod cloud;
mod mcp;
mod model;
mod notifications;
mod ple_file;
mod results;
mod skills;
mod tool_limit;

use std::rc::Rc;

use slint::ComponentHandle;

use crate::app::{Shared, Timers};
use crate::connecting::{on, Handles};
use crate::{forge, menus, AppWindow, SettingsPage};

pub use mcp::close_form as close_mcp_form;
pub use model::Page as ModelPage;

pub fn connect(ui: &AppWindow, app: &Shared, timers: &Rc<Timers>) {
    let handles = Handles { ui, app, timers };
    let to = &handles;
    on!(to.SettingsPage.on_close, |ui, app, timers| close(&ui, &app));
    on!(to.SettingsPage.on_open_section, |ui, app, timers, at| {
        if model::leave(&ui, &app) {
            ui.global::<SettingsPage>().set_at(at);
        }
    });
    model::connect(to);
    cloud::connect(to);
    appearance::connect(to);
    notifications::connect(to);
    results::connect(to);
    advanced::connect(to);
    tool_limit::connect(to);
    mcp::connect(to);
    skills::connect(to);
}

pub fn open(ui: &AppWindow, app: &Shared) {
    menus::close(ui, app);
    ui.global::<SettingsPage>().set_shown(true);
    forge::update(ui, &app.borrow());
    skills::look(app);
    refresh(ui, app);
}

/// Something that is shown here may have changed in another place.
pub fn refresh(ui: &AppWindow, app: &Shared) {
    if !ui.global::<SettingsPage>().get_shown() {
        return;
    }
    model::show(ui, app);
    cloud::show(ui, app);
    appearance::show(ui, app);
    notifications::show(ui, app);
    results::show(ui, app);
    advanced::show(ui, app);
    tool_limit::show(ui, app);
    mcp::show(ui, app);
    skills::show(ui, app);
}

pub fn close(ui: &AppWindow, app: &Shared) {
    if model::leave(ui, app) {
        ui.global::<SettingsPage>().set_shown(false);
        forge::update(ui, &app.borrow());
        ui.invoke_focus_input();
    }
}
