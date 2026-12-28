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
fn keyring() -> Option<Keyring> {
    if cfg!(test) || REFUSED.load(Ordering::Relaxed) { None } else { Keyring::open() }
}

/// What the form says about it, or `None` when a key is lost with the window.
pub fn keeper() -> Option<&'static str> {
    keyring().map(|_| "the keyring")
}

pub fn save(owner: &dyn Owner, key: &Key) -> Result<(), String> {
    if let Some(keyring) = keyring() {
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
    let kept = here().get(&name(owner)).cloned();
    kept.or_else(|| Keyring::load(&keyring()?, owner).ok()?)
}

/// Never asks the user anything.
pub fn has(owner: &dyn Owner) -> bool {
    here().contains_key(&name(owner)) || keyring().is_some_and(|keyring| keyring.has(owner))
}

pub fn forget(owner: &dyn Owner) {
    here().remove(&name(owner));
    if let Some(keyring) = keyring() {
        let _ = keyring.forget(owner);
    }
}

/// Every key that AnviLLM has saved, also of a service that is no longer in its list. Says what went wrong.
pub fn forget_all() -> Result<(), String> {
    here().clear();
    keyring().map_or(Ok(()), |keyring| keyring.forget_all()).map_err(|trouble| match trouble {
        Trouble::Locked => "the keyring is locked".to_owned(),
        Trouble::Broken => "the keyring did not delete them".to_owned(),
    })
}
