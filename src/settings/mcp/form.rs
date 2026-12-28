//! The form for adding or changing an MCP server. Its look is in `ui/mcp_form.slint`.

use slint::{ComponentHandle, SharedString};

use super::{ask, change};
use crate::app::Shared;
use crate::connecting::{on, Handles};
use crate::mcp::{clean_name, command_line, paste, secrets, Server};
use crate::{AppWindow, McpForm, McpSettings};

/// Stands for a value that was saved before. It is never shown again.
const SAVED: &str = "(saved)";

/// Name and value of each line of the environment.
type Values = Vec<(String, String)>;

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
            change(&ui, &app, |app| app.mcp.remove(at));
            // The numbers of the others have changed.
            ui.global::<McpSettings>().set_open(-1);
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
    let mut server = Server::new(&form.get_name(), &command, words);
    // It has no field of its own.
    server.folder = found.and_then(|found| found.into_iter().next()?.0.folder);
    Ok(vec![(server, read_values(&form.get_values())?)])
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
    let mut new = Vec::new();
    for (server, values) in found {
        new.push(keep_values(server, &values, old.as_ref())?);
    }
    // Only what really changed has to start again.
    let same = old.as_ref().is_some_and(|old| old.starts_like(&new[0]) && old.name == new[0].name && !read_values(&ui.global::<McpForm>().get_values()).is_ok_and(|values| values.iter().any(|(_, value)| value != SAVED)));
    let first = at.unwrap_or(app.borrow().mcp.servers.len());
    let count = new.len();
    if !same {
        change(ui, app, |app| new.into_iter().for_each(|server| app.mcp.put(at, server)));
        for at in first..first + count {
            if app.borrow().mcp.servers[at].on {
                ask(ui, app, at);
            }
        }
    }
    close(ui);
    Ok(())
}

/// Puts the values in their store, and takes over what the form doesn't show.
fn keep_values(mut server: Server, values: &Values, old: Option<&Server>) -> Result<Server, String> {
    server.name = clean_name(&server.name);
    if let Some(old) = old {
        server.on = old.on;
        server.folder.clone_from(&old.folder);
        server.left_out.clone_from(&old.left_out);
        server.tools.clone_from(&old.tools);
    }
    for (name, value) in values {
        let known = old.filter(|old| value == SAVED && old.values.contains(name));
        match known {
            Some(old) if old.name == server.name => {}
            // It has another name now, and its values go with it.
            Some(old) => secrets::save(&server.name, name, &secrets::load(&old.name, name).ok_or_else(|| format!("Enter {name} again"))?)?,
            None => secrets::save(&server.name, name, value)?,
        }
        server.values.push(name.clone());
    }
    for name in old.into_iter().flat_map(|old| &old.values) {
        let old = &old.expect("it has values").name;
        if *old != server.name || !server.values.contains(name) {
            secrets::forget(old, name);
        }
    }
    Ok(server)
}
