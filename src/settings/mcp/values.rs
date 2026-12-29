//! What the MCP form stores in the key store, and how it takes it back.

use crate::mcp::{clean_name, secrets, Server};

use super::form::{Values, SAVED};

/// What a save stored, so that it can be taken back when the list can't be saved.
#[derive(Debug)]
pub(super) struct Kept {
    pub(super) server: Server,
    /// Each value that was written, and what the store had before. `None` only when the store
    /// confirmed there was no value.
    pub(super) before: Vec<(String, Option<String>)>,
    /// The old configuration's values that go once the list is saved.
    pub(super) forget: Vec<(String, String)>,
}

pub(super) fn put_back(server: &str, before: &[(String, Option<String>)]) {
    for (name, old) in before {
        match old {
            Some(value) => {
                let _ = secrets::save(server, name, value);
            }
            None => secrets::forget(server, name),
        }
    }
}

/// Forgets old values only after the list is saved, and not ones the final list still uses.
pub(super) fn forget_old(kept: &[Kept]) {
    for one in kept {
        for (server, name) in &one.forget {
            let used = kept.iter().any(|other| other.server.name == *server && other.server.values.contains(name));
            if !used {
                secrets::forget(server, name);
            }
        }
    }
}

/// Puts the values in their store, and takes over what the form doesn't show.
pub(super) fn keep_values(mut server: Server, values: &Values, old: Option<&Server>) -> Result<Kept, String> {
    server.name = clean_name(&server.name);
    if let Some(old) = old {
        server.on = old.on;
        server.folder.clone_from(&old.folder);
        server.left_out.clone_from(&old.left_out);
    }
    // Everything is checked before anything is stored.
    let (mut names, mut writes) = (Vec::new(), Vec::new());
    for (name, value) in values {
        names.push(name.clone());
        let known = old.filter(|old| value == SAVED && old.values.contains(name));
        match known {
            Some(old) if old.name == server.name => {}
            Some(old) => {
                let moved = secrets::load(&old.name, name).ok_or_else(|| format!("Enter {name} again"))?;
                writes.push((name.clone(), moved));
            }
            None => {
                secrets::Values::check(name, value)?;
                writes.push((name.clone(), value.clone()));
            }
        }
    }
    server.values = names;
    // The cached tools stay only while what starts the server is the same.
    if let Some(old) = old.filter(|old| old.starts_like(&server)) {
        server.tools.clone_from(&old.tools);
    }
    let before = backup(&server.name, &writes)?;
    for (at, (name, value)) in writes.iter().enumerate() {
        if let Err(problem) = secrets::save(&server.name, name, value) {
            put_back(&server.name, &before[..at]);
            return Err(problem);
        }
    }
    let forget = old
        .into_iter()
        .flat_map(|old| old.values.iter().filter(|name| old.name != server.name || !server.values.contains(name)).map(move |name| (old.name.clone(), name.clone())))
        .collect();
    Ok(Kept { server, before, forget })
}

/// Reads what each value was before, and stops before any write if one cannot be read.
fn backup(server: &str, writes: &[(String, String)]) -> Result<Vec<(String, Option<String>)>, String> {
    backup_with(server, writes, secrets::try_load)
}

fn backup_with(server: &str, writes: &[(String, String)], mut read: impl FnMut(&str, &str) -> Result<Option<String>, String>) -> Result<Vec<(String, Option<String>)>, String> {
    writes.iter().map(|(name, _)| read(server, name).map(|old| (name.clone(), old))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_backup_read_stops_before_any_write() {
        let writes = vec![("TOKEN".to_owned(), "new".to_owned())];
        let mut reads = Vec::new();
        let result = backup_with("srv", &writes, |_, name| {
            reads.push(name.to_owned());
            Err("the keyring is locked".to_owned())
        });
        assert!(result.unwrap_err().contains("locked"));
        assert_eq!(reads, ["TOKEN"]);
    }

    #[test]
    fn a_backup_keeps_a_value_and_a_confirmed_absence_apart() {
        let writes = vec![("TOKEN".to_owned(), "new".to_owned()), ("OTHER".to_owned(), "new".to_owned())];
        let before = backup_with("srv", &writes, |_, name| if name == "TOKEN" { Ok(Some("old".to_owned())) } else { Ok(None) }).unwrap();
        assert_eq!(before, vec![("TOKEN".to_owned(), Some("old".to_owned())), ("OTHER".to_owned(), None)]);
    }
}
