//! The desktop's keyring on Linux (GNOME Keyring, KWallet, KeePassXC), over the Secret Service that all of them speak on
//! D-Bus: https://specifications.freedesktop.org/secret-service/. It keeps the key encrypted on the disk.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::time::Duration;

use zbus::blocking::{connection, Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{Key, Owner};

const SERVICE: &str = "org.freedesktop.secrets";
const START: &str = "/org/freedesktop/secrets";
/// A keyring that doesn't answer must not hold up the window for long.
const WAIT: Duration = Duration::from_secs(5);
/// For typing the password of the keyring.
const WAIT_FOR_USER: Duration = Duration::from_secs(90);

/// Session, parameters, the secret itself and its kind.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

#[derive(Debug)]
pub enum Trouble {
    /// The user did not unlock it.
    Locked,
    Broken,
}

impl From<zbus::Error> for Trouble {
    fn from(_: zbus::Error) -> Self {
        Self::Broken
    }
}

impl From<zbus::fdo::Error> for Trouble {
    fn from(_: zbus::fdo::Error) -> Self {
        Self::Broken
    }
}

type Outcome<T> = Result<T, Trouble>;

pub struct Keyring(Connection);

impl Keyring {
    /// `Ok(None)` when this desktop has no keyring.
    pub fn open() -> Outcome<Option<Self>> {
        let bus = connection::Builder::session()?.method_timeout(WAIT).build()?;
        let names = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let runs = names.name_has_owner(SERVICE.try_into().map_err(|_| Trouble::Broken)?)?;
        // It may be started only when somebody asks for it.
        let can_start = names.list_activatable_names()?.iter().any(|name| name.as_str() == SERVICE);
        if !runs && !can_start {
            return Ok(None);
        }
        let keyring = Self(bus);
        keyring.session()?;
        Ok(Some(keyring))
    }

    fn at<'a>(&self, path: impl TryInto<ObjectPath<'a>, Error: Into<zbus::Error>>, part: &'static str) -> Outcome<Proxy<'a>> {
        Ok(Proxy::new(&self.0, SERVICE, path, part)?)
    }

    fn service(&self) -> Outcome<Proxy<'static>> {
        self.at(START, "org.freedesktop.Secret.Service")
    }

    /// The key goes over the user's own bus, which no other user can read, so it isn't encrypted once more on the way.
    fn session(&self) -> Outcome<OwnedObjectPath> {
        let (_, session): (OwnedValue, OwnedObjectPath) = self.service()?.call("OpenSession", &("plain", Value::from("")))?;
        Ok(session)
    }

    /// What it has for this address: those that can be read now, and the locked ones.
    fn find(&self, owner: &dyn Owner) -> Outcome<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        self.search(about(owner))
    }

    fn search(&self, about: HashMap<&'static str, String>) -> Outcome<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        Ok(self.service()?.call("SearchItems", &(about,))?)
    }

    /// Without asking the user anything.
    pub fn has(&self, owner: &dyn Owner) -> bool {
        self.find(owner).is_ok_and(|(open, locked)| !open.is_empty() || !locked.is_empty())
    }

    pub fn load(&self, owner: &dyn Owner) -> Outcome<Option<Key>> {
        let (mut open, locked) = self.find(owner)?;
        if open.is_empty() && !locked.is_empty() {
            self.unlock(&locked)?;
            open = locked;
        }
        let Some(item) = open.first() else {
            return Ok(None);
        };
        let (_, _, bytes, _): Secret = self.at(item, "org.freedesktop.Secret.Item")?.call::<_, _, (Secret,)>("GetSecret", &(self.session()?,))?.0;
        let text = std::str::from_utf8(&bytes).map_err(|_| Trouble::Broken)?;
        owner.read(text).map(Some).map_err(|_| Trouble::Broken)
    }

    pub fn save(&self, owner: &dyn Owner, key: &Key) -> Outcome<()> {
        let place = self.usual_place()?;
        self.unlock(std::slice::from_ref(&place))?;
        let label = format!("AnviLLM: {}", owner.title());
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(label)),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(about(owner))),
        ]);
        let secret: Secret = (self.session()?, Vec::new(), key.0.clone().into_bytes(), "text/plain".to_owned());
        let place = self.at(&place, "org.freedesktop.Secret.Collection")?;
        // True: it takes the place of an older one.
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = place.call("CreateItem", &(properties, secret, true))?;
        self.ask_user(&prompt).map(drop)
    }

    pub fn forget(&self, owner: &dyn Owner) -> Outcome<()> {
        self.delete(self.find(owner)?)
    }

    pub fn forget_all(&self) -> Outcome<()> {
        self.delete(self.search(HashMap::from([ours()]))?)
    }

    fn delete(&self, (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)) -> Outcome<()> {
        for item in open.iter().chain(&locked) {
            let prompt: OwnedObjectPath = self.at(item, "org.freedesktop.Secret.Item")?.call("Delete", &())?;
            self.ask_user(&prompt)?;
        }
        Ok(())
    }

    /// The collection that the desktop uses. A new user may have none yet.
    fn usual_place(&self) -> Outcome<OwnedObjectPath> {
        let place: OwnedObjectPath = self.service()?.call("ReadAlias", &("default",))?;
        if place.as_str() != "/" {
            return Ok(place);
        }
        let properties = HashMap::from([("org.freedesktop.Secret.Collection.Label", Value::from("Login"))]);
        let (place, prompt): (OwnedObjectPath, OwnedObjectPath) =
            self.service()?.call("CreateCollection", &(properties, "default"))?;
        match self.ask_user(&prompt)? {
            Some(made) => made.try_into().map_err(|_| Trouble::Broken),
            None => Ok(place),
        }
    }

    fn unlock(&self, what: &[OwnedObjectPath]) -> Outcome<()> {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = self.service()?.call("Unlock", &(what,))?;
        self.ask_user(&prompt).map(drop)
    }

    /// Waits for the keyring's own window, if it needs one. `None` when it doesn't.
    fn ask_user(&self, prompt: &OwnedObjectPath) -> Outcome<Option<OwnedValue>> {
        if prompt.as_str() == "/" {
            return Ok(None);
        }
        let window = self.at(prompt.clone().into_inner(), "org.freedesktop.Secret.Prompt")?;
        let mut ended = window.receive_signal("Completed")?;
        let _: () = window.call("Prompt", &("",))?;
        let (tell, told) = channel();
        std::thread::spawn(move || tell.send(ended.next().and_then(|signal| signal.body().deserialize::<(bool, OwnedValue)>().ok())));
        match told.recv_timeout(WAIT_FOR_USER) {
            Ok(Some((false, result))) => Ok(Some(result)),
            Ok(Some((true, _))) => Err(Trouble::Locked),
            Ok(None) => Err(Trouble::Broken),
            Err(_) => {
                let _: Result<(), _> = window.call("Dismiss", &());
                Err(Trouble::Locked)
            }
        }
    }
}

fn ours() -> (&'static str, String) {
    ("application", "AnviLLM".to_owned())
}

/// How the key is found again.
fn about(owner: &dyn Owner) -> HashMap<&'static str, String> {
    HashMap::from([ours(), ("address", owner.place())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::address::Address;

    /// Needs a keyring, best one of its own: `dbus-run-session -- sh -c 'echo -n x | gnome-keyring-daemon --unlock; cargo test ...'`
    #[test]
    #[ignore = "uses the keyring of this desktop"]
    fn a_real_keyring_keeps_a_key() {
        let address = Address::read("https://anvillm-test.example/v1").unwrap();
        let (old, new) = (Key::read("old-1").unwrap(), Key::read("new-2").unwrap());
        let open = || Keyring::open().expect("the keyring failed").expect("there is no keyring");
        open().save(&address, &old).unwrap();
        open().save(&address, &new).unwrap();
        assert!(open().has(&address));
        assert!(open().load(&address).unwrap() == Some(new));
        open().forget(&address).unwrap();
        assert!(!open().has(&address) && open().load(&address).unwrap().is_none());
        open().save(&address, &old).unwrap();
        open().forget_all().unwrap();
        assert!(!open().has(&address));
    }
}
