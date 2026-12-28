//! A program and everything it starts, held together so that all of it ends at once. For the model's
//! commands and for MCP servers.

use std::process::{Child, Command};
#[cfg(not(windows))]
use std::process::Stdio;

#[cfg(windows)]
use crate::windows_job::{Job, Limits};

/// How much it may take, on Windows.
#[derive(Clone, Copy)]
pub enum Room {
    /// A command of the model.
    Tool,
    /// An MCP server, which may start a whole browser or editor.
    Server,
    /// The reader of one document. See `src/documents/apart.rs`.
    Document,
}

pub struct Family {
    pub child: Child,
    #[cfg(windows)]
    job: Job,
}

/// By its place, because a folder in PATH could have another program of that name.
#[cfg(not(windows))]
fn kill() -> &'static str {
    ["/usr/bin/kill", "/bin/kill"].into_iter().find(|path| std::path::Path::new(path).is_file()).unwrap_or("kill")
}

impl Family {
    #[cfg(windows)]
    pub fn start(command: &mut Command, room: Room) -> Result<Self, String> {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let limits = match room {
            Room::Tool => Limits::TOOLS,
            Room::Server => Limits::SERVER,
            Room::Document => Limits::DOCUMENT,
        };
        let job = Job::new(limits).ok_or("Windows can't hold the program together.")?;
        let mut child =
            command.creation_flags(NO_WINDOW).spawn().map_err(|error| error.to_string())?;
        if !job.add(&child) {
            let _ = child.kill();
            return Err("Windows can't hold the program together.".to_owned());
        }
        Ok(Self { child, job })
    }

    #[cfg(not(windows))]
    pub fn start(command: &mut Command, _: Room) -> Result<Self, String> {
        use std::os::unix::process::CommandExt;
        let child = command.process_group(0).spawn().map_err(|error| error.to_string())?;
        Ok(Self { child })
    }

    pub fn end(&mut self) {
        #[cfg(windows)]
        self.job.end();
        #[cfg(not(windows))]
        let _ = Command::new(kill())
            .args(["-9", "--", &format!("-{}", self.child.id())])
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
