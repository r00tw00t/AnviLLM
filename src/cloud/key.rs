//! The key of a service. Windows keeps it in its own store for passwords (Credential Manager), Linux in the desktop's
//! keyring, tied to the address it belongs to. AnviLLM never writes it to a file, a chat or an error. The secret values
//! of MCP servers lie there too.

use super::address::Address;

#[cfg(not(windows))]
mod keyring;
#[cfg(not(windows))]
#[path = "key/linux.rs"]
mod store;

/// Windows takes no longer ones.
const LONGEST: usize = 2_000;

/// Has no `Debug` on purpose, so that it can't end up in a message.
#[derive(Clone, PartialEq)]
pub struct Key(String);

/// What a key belongs to.
pub trait Owner {
    /// Its name in the store. Another one never gets the key.
    fn place(&self) -> String;
    /// For people who look into the store.
    #[cfg_attr(windows, allow(dead_code))] // Only a keyring shows it.
    fn title(&self) -> String;
    /// Whether what was typed, or found in the store, can be its key.
    fn read(&self, text: &str) -> Result<Key, String> {
        Key::read(text)
    }
}

impl Owner for Address {
    fn place(&self) -> String {
        self.origin()
    }

    fn title(&self) -> String {
        self.host.clone()
    }
}

impl Key {
    /// A value for a program, not for a header. It may have spaces and letters of any language.
    pub fn read_value(text: &str) -> Result<Self, String> {
        let fits = !text.is_empty() && text.len() <= LONGEST && !text.chars().any(char::is_control);
        fits.then(|| Self(text.to_owned())).ok_or_else(|| format!("A value is empty, has several lines or is longer than {LONGEST} characters"))
    }

    /// Only for the program it belongs to.
    pub fn value(&self) -> &str {
        &self.0
    }

    /// What was typed or pasted. Anything but plain letters and signs can't be part of a key.
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let fits = !text.is_empty() && text.len() <= LONGEST && text.bytes().all(|letter| letter.is_ascii_graphic());
        fits.then(|| Self(text.to_owned())).ok_or_else(|| "This doesn't look like an API key".to_owned())
    }

    /// For the header, and nothing else.
    pub fn header(&self) -> String {
        format!("Bearer {}", self.0)
    }

    /// A service may repeat the key in its answer. That is never shown.
    pub fn take_out_of(&self, text: &str) -> String {
        text.replace(&self.0, "[key]")
    }
}

/// What to do when a service has none.
pub const MISSING: &str = if cfg!(windows) {
    "Enter it again in Settings, Other models, Edit"
} else {
    "If your keyring is locked, unlock it and choose the model again. Or enter the key again in Settings, Other models, Edit"
};

/// The name in the store.
fn name(owner: &dyn Owner) -> String {
    format!("AnviLLM/{}", owner.place())
}

pub use store::{forget, forget_all, has, keeper, load, save, try_load};

#[cfg(windows)]
mod store {
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    use super::{name, Key, Owner};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// What the form says about it.
    pub fn keeper() -> Option<&'static str> {
        Some("Windows")
    }

    pub fn has(owner: &dyn Owner) -> bool {
        load(owner).is_some()
    }

    pub fn save(owner: &dyn Owner, key: &Key) -> Result<(), String> {
        let (mut target, mut user, mut bytes) = (wide(&name(owner)), wide("AnviLLM"), key.0.clone().into_bytes());
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..CREDENTIALW::default()
        };
        // SAFETY: everything the credential points to lives until the call is done.
        let saved = unsafe { CredWriteW(&credential, 0) } != 0;
        let problem = || format!("Windows did not save the key: {}", std::io::Error::last_os_error());
        saved.then_some(()).ok_or_else(problem)
    }

    pub fn try_load(owner: &dyn Owner) -> Result<Option<Key>, String> {
        let target = wide(&name(owner));
        let mut found: *mut CREDENTIALW = null_mut();
        // SAFETY: Windows fills in `found` when it says so, and gets it back afterwards.
        unsafe {
            if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                    return Ok(None);
                }
                return Err(format!("Windows did not read the key: {error}"));
            }
            let (start, length) = ((*found).CredentialBlob, (*found).CredentialBlobSize as usize);
            let bytes = if start.is_null() { Vec::new() } else { std::slice::from_raw_parts(start, length).to_vec() };
            CredFree(found.cast());
            let text = std::str::from_utf8(&bytes).map_err(|_| "The saved key is not text".to_owned())?;
            owner.read(text).map(Some)
        }
    }

    pub fn load(owner: &dyn Owner) -> Option<Key> {
        try_load(owner).ok().flatten()
    }

    pub fn forget(owner: &dyn Owner) {
        let target = wide(&name(owner));
        // SAFETY: the name ends with a zero. If there is no such key, nothing happens.
        unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    }

    /// Every key that AnviLLM has saved, also of a service that is no longer in its list. Says what went wrong.
    pub fn forget_all() -> Result<(), String> {
        let problem = || std::io::Error::last_os_error();
        let gone = |error: &std::io::Error| error.raw_os_error() == Some(ERROR_NOT_FOUND as i32);
        let ours = wide("AnviLLM/*");
        let (mut count, mut all) = (0, null_mut());
        // SAFETY: Windows fills in both when it says so. The names live until the list goes back.
        unsafe {
            if CredEnumerateW(ours.as_ptr(), 0, &mut count, &mut all) == 0 {
                // Windows says so when there are none.
                return Some(problem()).filter(|error| !gone(error)).map_or(Ok(()), |error| Err(error.to_string()));
            }
            let mut left = None;
            for &credential in std::slice::from_raw_parts(all, count as usize) {
                if CredDeleteW((*credential).TargetName, CRED_TYPE_GENERIC, 0) == 0 {
                    left = Some(problem()).filter(|error| !gone(error)).or(left);
                }
            }
            CredFree(all.cast());
            left.map_or(Ok(()), |error| Err(error.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_belongs_to_one_address() {
        let place = |port| Address::read(&format!("http://127.0.0.1:{port}/v1")).unwrap();
        let (mine, other) = (place(4001), place(4002));
        let key = Key::read(" abc-123\n").unwrap();
        save(&mine, &key).unwrap();
        assert!(load(&mine) == Some(key.clone()) && load(&other).is_none());
        assert!(try_load(&other).unwrap().is_none(), "a missing key is confirmed absent");
        assert!(try_load(&mine).unwrap().is_some(), "an existing key is read");
        assert_eq!(key.take_out_of("Wrong key abc-123!"), "Wrong key [key]!");
        forget(&mine);
        assert!(load(&mine).is_none());
    }

    #[test]
    fn a_key_can_not_smuggle_in_a_header() {
        assert!(Key::read("abc\r\nX-Other: 1").is_err());
        assert!(Key::read("  ").is_err() && Key::read("nyckel å").is_err());
    }
}
