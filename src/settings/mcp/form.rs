//! The form for adding or changing an MCP server. Its look is in `ui/mcp_form.slint`.

use slint::{ComponentHandle, SharedString};

use super::values::{forget_old, keep_values, put_back};
use super::{ask, change, show};
use crate::app::Shared;
use crate::connecting::{on, Handles};
use crate::mcp::{command_line, paste, secrets, Server};
use crate::{AppWindow, McpForm, McpSettings};

/// Stands for a value that was saved before. It is never shown again.
pub(super) const SAVED: &str = "(saved)";

/// Name and value of each line of the environment.
pub(super) type Values = Vec<(String, String)>;

pub fn connect(to: &Handles) {
    on!(to.McpSettings.on_edit, |ui, app, timers, at| open(&ui, &app, usize::try_from(at).ok()));
    on!(to.McpForm.on_json_edited, |ui, app, timers| pasted(&ui));
    on!(to.McpForm.on_edited, |ui, app, timers| ui.global::<McpForm>().set_message(SharedString::new()));
    on!(to.McpForm.on_save, |ui, app, timers| {
        if let Err(problem) = save(&ui, &app) {
            ui.global::<McpForm>().set_message(problem.into());
        }
    });
    on!(to.McpForm.on_delete, |ui, app, timers| {
        if let Some(at) = place(&ui, &app) {
            let gone = app.borrow().mcp.servers.get(at).cloned();
            let before = app.borrow().mcp.snapshot();
            if change(&ui, &app, |app| {
                app.mcp.take(at);
            })
            .is_ok()
            {
                if let Some(server) = gone {
                    for name in &server.values {
                        secrets::forget(&server.name, name);
                    }
                }
                // The numbers of the others have changed.
                ui.global::<McpSettings>().set_open(-1);
            } else {
                app.borrow_mut().mcp.restore(before);
                show(&ui, &app);
            }
        }
        close(&ui);
    });
    on!(to.McpForm.on_cancel, |ui, app, timers| close(&ui));
}

fn open(ui: &AppWindow, app: &Shared, at: Option<usize>) {
    let form = ui.global::<McpForm>();
    let app = app.borrow();
    let server = at.and_then(|at| app.mcp.servers.get(at));
    form.set_known(server.is_some());
    form.set_editing(server.map_or("", |server| &server.name).into());
    form.set_json(SharedString::new());
    form.set_several(0);
    form.set_message(SharedString::new());
    form.set_keeper(secrets::keeper().unwrap_or_default().into());
    let values = server.into_iter().flat_map(|server| &server.values);
    fill(ui, server, &values.map(|name| (name.clone(), SAVED.to_owned())).collect::<Vec<_>>());
    form.set_shown(true);
}

pub fn close(ui: &AppWindow) {
    let form = ui.global::<McpForm>();
    // Values stay nowhere but in their store.
    form.set_json(SharedString::new());
    form.set_values(SharedString::new());
    form.set_shown(false);
}

fn fill(ui: &AppWindow, server: Option<&Server>, values: &[(String, String)]) {
    let form = ui.global::<McpForm>();
    form.set_name(server.map_or("", |server| &server.name).into());
    let command = |server: &Server| command_line::join([server.command.as_str()].into_iter().chain(server.arguments.iter().map(String::as_str)));
    form.set_command(server.map(command).unwrap_or_default().into());
    let lines: Vec<_> = values.iter().map(|(name, value)| format!("{name}={value}")).collect();
    form.set_values(lines.join("\n").into());
}

/// Which of the servers is being changed. The list may have moved, so it is known by its name.
fn place(ui: &AppWindow, app: &Shared) -> Option<usize> {
    let name = ui.global::<McpForm>().get_editing();
    app.borrow().mcp.servers.iter().position(|server| server.name == name.as_str())
}

/// One server goes into the fields, where it can still be changed.
fn pasted(ui: &AppWindow) {
    let form = ui.global::<McpForm>();
    let text = form.get_json();
    form.set_several(0);
    let message = match paste::read(&text) {
        _ if text.trim().is_empty() => String::new(),
        Ok(found) if found.len() == 1 => {
            fill(ui, Some(&found[0].0), &found[0].1);
            "The fields have been filled in".to_owned()
        }
        Ok(found) => {
            form.set_several(found.len() as i32);
            found.iter().map(|(server, _)| server.name.as_str()).collect::<Vec<_>>().join(", ")
        }
        Err(problem) => problem,
    };
    form.set_message(message.into());
}

/// What the form says: the servers with their values.
fn written(ui: &AppWindow) -> Result<Vec<paste::Found>, String> {
    let form = ui.global::<McpForm>();
    let found = paste::read(&form.get_json()).ok();
    if form.get_several() > 1 {
        return found.ok_or_else(|| "This is not valid JSON".to_owned());
    }
    let mut words = command_line::split(&form.get_command())?;
    if words.is_empty() {
        return Err("Enter the command first".to_owned());
    }
    let command = words.remove(0);
    let field = form.get_values();
    let imported = found.as_ref().and_then(|found| found.first());
    let mut server = Server::new(&form.get_name(), &command, words);
    // They have no fields of their own.
    if let Some((old, _)) = imported {
        server.folder.clone_from(&old.folder);
        server.on = old.on;
    }
    Ok(vec![(server, preserved_values(imported, field.as_str())?)])
}

/// Imported values stay exact while their field is untouched; typed ones are trimmed.
pub(super) fn preserved_values(imported: Option<&paste::Found>, field: &str) -> Result<Values, String> {
    if let Some((_, values)) = imported {
        let shown = values.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("\n");
        if shown == field {
            return Ok(values.clone());
        }
    }
    read_values(field)
}

pub(super) fn read_values(text: &str) -> Result<Values, String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let mut values = Values::new();
    for line in lines {
        let fits = |name: &str| !name.is_empty() && !name.contains(char::is_whitespace);
        let Some((name, value)) = line.split_once('=').map(|(name, value)| (name.trim(), value.trim())).filter(|(name, _)| fits(name)) else {
            // Not the line itself, which may be a secret without its name.
            return Err("Write each value as NAME=value".to_owned());
        };
        if values.iter().any(|(known, _)| known == name) {
            return Err(format!("{name} is listed twice"));
        }
        values.push((name.to_owned(), value.to_owned()));
    }
    Ok(values)
}

fn save(ui: &AppWindow, app: &Shared) -> Result<(), String> {
    let at = place(ui, app);
    let found = written(ui)?;
    let names: Vec<String> = found.iter().map(|(server, _)| server.name.clone()).collect();
    for (number, name) in names.iter().enumerate() {
        if name.is_empty() {
            return Err("The name must contain letters from a to z".to_owned());
        }
        let taken = app.borrow().mcp.servers.iter().enumerate().any(|(other, server)| Some(other) != at && server.name.eq_ignore_ascii_case(name));
        if taken || names[..number].iter().any(|other| other.eq_ignore_ascii_case(name)) {
            return Err(format!("There is already a server called {name}"));
        }
    }
    let old = at.map(|at| app.borrow().mcp.servers[at].clone());
    let mut kept = Vec::new();
    for (server, values) in found {
        match keep_values(server, &values, old.as_ref()) {
            Ok(one) => kept.push(one),
            Err(problem) => {
                for one in &kept {
                    put_back(&one.server.name, &one.before);
                }
                return Err(problem);
            }
        }
    }
    // Only what really changed has to start again.
    let same = old.as_ref().is_some_and(|old| {
        kept.len() == 1
            && old.name == kept[0].server.name
            && old.starts_like(&kept[0].server)
            && !read_values(&ui.global::<McpForm>().get_values()).is_ok_and(|values| values.iter().any(|(_, value)| value != SAVED))
    });
    if !same {
        let servers: Vec<Server> = kept.iter().map(|one| one.server.clone()).collect();
        let ask_names: Vec<String> = servers.iter().filter(|server| server.on).map(|server| server.name.clone()).collect();
        let before = app.borrow().mcp.snapshot();
        let changed = change(ui, app, move |app| {
            let mut servers = servers.into_iter();
            if let Some(first) = servers.next() {
                app.mcp.put(at, first);
                for server in servers {
                    app.mcp.put(None, server);
                }
            }
        });
        if let Err(problem) = changed {
            // The old values go back before the routes are published again, and the form keeps what was typed.
            for one in &kept {
                put_back(&one.server.name, &one.before);
            }
            app.borrow_mut().mcp.restore(before);
            show(ui, app);
            return Err(problem);
        }
        // Only after the list is saved are the old values forgotten.
        forget_old(&kept);
        for name in ask_names {
            let at = app.borrow().mcp.servers.iter().position(|server| server.name == name);
            if let Some(at) = at { ask(ui, app, at); }
        }
    } else {
        forget_old(&kept);
    }
    close(ui);
    Ok(())
}
