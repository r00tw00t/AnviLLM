//! Where a key is kept on Linux: in the desktop's keyring. Without one it is gone when the window closes, and it never
//! lies in a file.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::keyring::{Keyring, Trouble};
use super::{name, Key, Owner};

/// Only for this run of the program.
static HERE: LazyLock<Mutex<HashMap<String, Key>>> = LazyLock::new(Mutex::default);
/// The keyring is there, but did not take a key.
static REFUSED: AtomicBool = AtomicBool::new(false);

fn here() -> MutexGuard<'static, HashMap<String, Key>> {
    HERE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tests must never touch the user's own.
fn keyring() -> Result<Option<Keyring>, Trouble> {
    if cfg!(test) || REFUSED.load(Ordering::Relaxed) {
        Ok(None)
    } else {
        Keyring::open()
    }
}

fn why(trouble: Trouble) -> String {
    match trouble {
        Trouble::Locked => "the keyring is locked".to_owned(),
        Trouble::Broken => "the keyring did not read the key".to_owned(),
    }
}

/// What the form says about it, or `None` when a key is lost with the window.
pub fn keeper() -> Option<&'static str> {
    keyring().ok().flatten().map(|_| "the keyring")
}

pub fn save(owner: &dyn Owner, key: &Key) -> Result<(), String> {
    if let Some(keyring) = keyring().ok().flatten() {
        return match keyring.save(owner, key) {
            Ok(()) => {
                here().remove(&name(owner));
                Ok(())
            }
            Err(trouble) => {
                REFUSED.store(true, Ordering::Relaxed);
                let why = if matches!(trouble, Trouble::Locked) { "is locked" } else { "did not save the key" };
                Err(format!("The keyring {why}. Press Save again to keep the API key only until AnviLLM closes"))
            }
        };
    }
    here().insert(name(owner), key.clone());
    Ok(())
}

/// May ask the user to unlock the keyring, and waits for that.
pub fn load(owner: &dyn Owner) -> Option<Key> {
    try_load(owner).ok().flatten()
}

/// Reads the key and says why when the store could not be read.
pub fn try_load(owner: &dyn Owner) -> Result<Option<Key>, String> {
    let kept = here().get(&name(owner)).cloned();
    if kept.is_some() {
        return Ok(kept);
    }
    let Some(keyring) = keyring().map_err(why)? else { return Ok(None) };
    keyring.load(owner).map_err(why)
}

/// Never asks the user anything.
pub fn has(owner: &dyn Owner) -> bool {
    here().contains_key(&name(owner)) || keyring().ok().flatten().is_some_and(|keyring| keyring.has(owner))
}

pub fn forget(owner: &dyn Owner) {
    here().remove(&name(owner));
    if let Some(keyring) = keyring().ok().flatten() {
        let _ = keyring.forget(owner);
    }
}

/// Every key that AnviLLM has saved, also of a service that is no longer in its list. Says what went wrong.
pub fn forget_all() -> Result<(), String> {
    here().clear();
    keyring().ok().flatten().map_or(Ok(()), |keyring| keyring.forget_all()).map_err(|trouble| match trouble {
        Trouble::Locked => "the keyring is locked".to_owned(),
        Trouble::Broken => "the keyring did not delete them".to_owned(),
    })
}
