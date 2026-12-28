//! Writes a file as a whole or not at all.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::storage::new_id;

/// Write beside the file and swap them, so an older file stays as it is when this fails. The name
/// beside it is a new one, so nothing of the user's is hit.
pub fn whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let beside = file.with_file_name(format!("anvillm-{}.tmp", new_id()));
    let mut out = File::create_new(&beside)?;
    let written = out.write_all(bytes).and_then(|()| out.sync_all());
    drop(out);
    let done = written.and_then(|()| fs::rename(&beside, file));
    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }
    done
}
