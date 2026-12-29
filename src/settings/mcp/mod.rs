//! MCP servers, in the section Advanced: the switch, the servers and their tools.

mod form;
#[cfg(test)]
mod tests;
mod values;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{App, Shared};
use crate::connecting::{on, Handles};
use crate::mcp::{is_running, Mcp, Names, Server};
use crate::mcp::secrets::Values;
use crate::{AppWindow, McpLine, McpSettings, McpTool};

pub use form::close as close_form;

/// Part of the chat above which the tools are worth a warning.
const MUCH: usize = 8;

pub fn connect(to: &Handles) {
    form::connect(to);
    on!(to.McpSettings.on_toggled, |ui, app, timers| {
        let mcp = |app: &mut App| app.mcp.on = !app.mcp.on;
        let _ = change(&ui, &app, mcp);
        // Nothing of them is seen any more, or for the first time.
        ui.global::<McpSettings>().set_open(-1);
    });
    on!(to.McpSettings.on_toggle_server, |ui, app, timers, at| {
        let _ = change(&ui, &app, |app| {
            if let Some(server) = app.mcp.servers.get_mut(at as usize) {
                server.on = !server.on;
            }
        });
        let new = app.borrow().mcp.servers.get(at as usize).is_some_and(|server| server.on && server.tools.is_empty());
        if new {
            ask(&ui, &app, at as usize);
        }
    });
    on!(to.McpSettings.on_toggle_tool, |ui, app, timers, number| {
        let at = ui.global::<McpSettings>().get_open();
        let _ = change(&ui, &app, |app| {
            let Some(server) = app.mcp.servers.get_mut(at as usize) else { return };
            let Some(name) = server.tools.get(number as usize).map(|tool| tool.name.clone()) else { return };
            match server.left_out.iter().position(|left_out| *left_out == name) {
                Some(found) => drop(server.left_out.remove(found)),
                None => server.left_out.push(name),
            }
        });
    });
    on!(to.McpSettings.on_show_tools, |ui, app, timers, at| {
        let settings = ui.global::<McpSettings>();
        settings.set_open(if settings.get_open() == at { -1 } else { at });
        show(&ui, &app);
    });
    on!(to.McpSettings.on_look_again, |ui, app, timers, at| ask(&ui, &app, at as usize));
    on!(to.McpSettings.on_answered, |ui, app, timers| {
        // It may arrive with the settings closed.
        if app.borrow_mut().mcp.take_answers() {
            let _ = change(&ui, &app, |_| {});
        }
    });
}

fn change(ui: &AppWindow, app: &Shared, work: impl FnOnce(&mut App)) -> Result<(), String> {
    let saved = {
        let app = &mut *app.borrow_mut();
        work(app);
        app.mcp.changed()
    };
    ui.global::<McpSettings>().set_problem(saved.as_ref().err().cloned().unwrap_or_default().into());
    show(ui, app);
    saved
}

/// Starts the server and lists its tools.
fn ask(ui: &AppWindow, app: &Shared, at: usize) {
    let weak = ui.as_weak();
    app.borrow_mut().mcp.ask_for_tools(at, move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.global::<McpSettings>().invoke_answered());
    });
    show(ui, app);
}

pub fn show(ui: &AppWindow, app: &Shared) {
    let settings = ui.global::<McpSettings>();
    let app = app.borrow();
    let mcp = &app.mcp;
    settings.set_on(mcp.on);
    let loaded: Vec<Values> = mcp.servers.iter().map(Mcp::values).collect();
    let names: Vec<Names> = mcp.servers.iter().map(Names::new).collect();
    settings.set_servers(rows(mcp.servers.iter().zip(&loaded).zip(&names).map(|((server, values), names)| line(mcp, server, values, names))));
    let open = settings.get_open() as usize;
    settings.set_tools(rows(mcp.servers.get(open).zip(loaded.get(open)).zip(names.get(open)).into_iter().flat_map(|((server, values), names)| tools(server, values, names))));
    let used: Vec<usize> = mcp.servers.iter().zip(&loaded).zip(&names).filter(|((server, _), _)| server.on).map(|((server, values), names)| Mcp::tokens_with(server, values, names)).collect();
    settings.set_total(total(&used, app.model.info().map(|info| info.context_tokens)).into());
}

fn rows<T: Clone + 'static>(all: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(all.collect::<Vec<_>>()))
}

fn line(mcp: &Mcp, server: &Server, values: &Values, names: &Names) -> McpLine {
    let asking = mcp.is_asked(&server.name);
    let used = server.tools.iter().filter(|tool| server.uses(tool) && Mcp::can_be_used_with(server, tool, values, names)).count();
    let about = match (asking, server.tools.len()) {
        (true, _) => "Starting the server to get its list of tools. The first time, it may have to be downloaded.".to_owned(),
        (_, 0) => "No tools yet.".to_owned(),
        (_, all) => format!("{used} of {all} tools, about {} tokens in every chat.", Mcp::tokens_with(server, values, names)),
    };
    McpLine {
        name: server.name.as_str().into(),
        about: about.into(),
        badge: if server.on && !asking && is_running(&server.name) { "Running" } else { "" }.into(),
        problem: mcp.problem(&server.name).into(),
        on: server.on,
        asking,
    }
}

fn tools<'a>(server: &'a Server, values: &'a Values, names: &'a Names) -> impl Iterator<Item = McpTool> + 'a {
    server.tools.iter().map(move |tool| {
        let usable = Mcp::can_be_used_with(server, tool, values, names);
        let about = tool.description.trim().lines().next().unwrap_or_default();
        McpTool {
            name: tool.name.as_str().into(),
            about: if usable { about } else { "Can't be used: its description is too long or in an unsupported format." }.into(),
            on: usable && server.uses(tool),
            usable,
        }
    })
}

/// How much of every chat all of them take.
fn total(each: &[usize], context: Option<usize>) -> String {
    let tokens: usize = each.iter().sum();
    let all = format!("These tools take about {tokens} tokens in every chat");
    match context.filter(|&context| tokens * MUCH > context) {
        Some(context) => format!("{all}, {}% of the context. Turn off tools you don't need to leave more room.", tokens * 100 / context),
        // One server says it itself.
        None if each.len() < 2 => String::new(),
        None => format!("{all}."),
    }
}
