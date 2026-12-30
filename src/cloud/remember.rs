//! The model of the last time is used again at the next start. Until another one was chosen, that
//! is the one on this computer. Starting with a cloud model sends nothing: it only talks to its
//! service while it answers a message.

use serde::{Deserialize, Serialize};

use super::{connect, Service};
use crate::engine::{self, Model};
use crate::storage::List;

/// Names the model in the list. Its place there can change, and its settings too.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Chosen {
    address: String,
    model: String,
}

impl Chosen {
    pub fn new(service: &Service) -> Self {
        Self { address: service.address.clone(), model: service.model.clone() }
    }

    fn is(&self, service: &Service) -> bool {
        self.address == service.address && self.model == service.model
    }
}

/// Its place among the cloud models, or `None` for the model on this computer.
fn place(list: Option<&List>) -> Option<usize> {
    let list = list?;
    let chosen = list.chosen.as_ref()?;
    list.cloud.iter().position(|service| chosen.is(service))
}

/// The model to start with. The one on this computer is not even begun to load when it is another.
pub fn at_start(list: Option<&List>) -> (Option<usize>, Box<dyn Model>) {
    start_with(list, engine::simulation_requested())
}

fn start_with(list: Option<&List>, simulated: bool) -> (Option<usize>, Box<dyn Model>) {
    // Whoever asks for prepared replies must not reach a service.
    let at = place(list).filter(|_| !simulated);
    match (at, list) {
        (Some(at), Some(list)) => (Some(at), connect(list.cloud[at].clone())),
        _ => (None, engine::local_model(simulated)),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::time::Duration;

    use super::*;
    use crate::engine::{Connection, State};

    fn list(address: &str) -> List {
        let cloud = vec![Service::new("https://a.b/v1", "one"), Service::new(address, "two")];
        List { chosen: Some(Chosen::new(&cloud[1])), cloud, ..List::default() }
    }

    #[test]
    fn the_same_model_is_found_again() {
        let mut list = list("http://localhost:1234/v1");
        assert_eq!(place(Some(&list)), Some(1));
        list.cloud.remove(0);
        assert_eq!(place(Some(&list)), Some(0), "it has moved up");
        list.cloud.clear();
        assert_eq!(place(Some(&list)), None, "it was deleted");
    }

    #[test]
    fn without_a_choice_it_is_the_model_on_this_computer() {
        assert_eq!(place(None), None);
        let list = List { chosen: None, ..list("http://localhost:1234/v1") };
        let (at, model) = at_start(Some(&list));
        assert!(at.is_none() && model.cloud().is_none());
        assert_eq!(
            model.simulated(),
            !cfg!(any(feature = "local-server", feature = "strata"))
        );
    }

    #[test]
    fn simulated_replies_take_precedence_even_with_a_saved_choice() {
        let saved = list("https://example.org/v1");
        for choice in [None, Some(&saved)] {
            let (at, model) = start_with(choice, true);
            assert_eq!(at, None);
            assert!(model.simulated());
        }
    }

    #[test]
    fn a_normal_start_uses_the_saved_service() {
        let saved = list("https://example.org/v1");
        let (at, model) = start_with(Some(&saved), false);
        assert_eq!(at, Some(1));
        assert_eq!(model.origin(), Some(saved.cloud[1].origin()));
    }

    #[test]
    fn lists_with_and_without_a_choice_can_be_read() {
        let old: List = serde_json::from_str(r#"{"version":1}"#).unwrap();
        assert!(old.chosen.is_none());
        let list = list("http://localhost:1234/v1");
        let read: List = serde_json::from_str(&serde_json::to_string(&list).unwrap()).unwrap();
        assert_eq!(read.chosen, list.chosen);
    }

    #[test]
    fn a_start_sends_nothing() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let list = list(&format!("http://{}/v1", server.local_addr().unwrap()));
        let (at, model) = at_start(Some(&list));
        let mut model = Connection::open(model);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(at, Some(1));
        assert!(matches!(model.state(), State::Ready(_)));
        assert!(server.accept().is_err(), "nobody has called");
        model.close();
    }
}
