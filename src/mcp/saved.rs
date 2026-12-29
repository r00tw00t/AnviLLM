//! The servers on the disk, in a file of their own beside the list of chats.

use std::io::{ErrorKind, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::server::Server;

pub const FILE: &str = "mcp.json";

#[derive(Default, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub servers: Vec<Server>,
}

/// Nothing there is the usual case. A file that can't be read is not written over: it is put aside,
/// or reported so that nothing is saved over it.
pub fn load(folder: &Path) -> Result<Saved, String> {
    let file = folder.join(FILE);
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Saved::default()),
        Err(error) => return Err(format!("{} can't be read: {error}", file.display())),
    };
    Ok(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = std::fs::rename(&file, folder.join("mcp.broken.json"));
        Saved::default()
    }))
}

/// Write beside the old file and swap them, so a crash never leaves half a file.
pub fn save(folder: &Path, saved: &Saved) -> std::io::Result<()> {
    let (file, new) = (folder.join(FILE), folder.join("mcp.new"));
    if !saved.on && saved.servers.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let mut out = std::fs::File::create(&new)?;
    out.write_all(&serde_json::to_vec(saved)?)?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&new, &file)
}
