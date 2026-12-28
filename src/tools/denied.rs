//! After "Deny". A model that has to go on without a result likes to give an earlier or a made-up one in its place,
//! and words alone did not keep Qwen from it. So when a round of tools brought nothing because the user said no,
//! the model isn't asked at all: the answer pauses, and the user says what comes next.

use super::{Activity, State};

/// What the model reads for a call that did not run, once the chat goes on.
pub const DENIED: &str = "The user did not allow this, so it did not run and there is no result. Do not send it again. \
    Nothing earlier in this chat takes its place, and do not make a result up. If the user has not asked for something \
    else since, say in one short sentence that you can't answer or do it without this.";

/// The user has refused something in this round, and nothing else in it gave a result to go on with.
pub fn only_denied(calls: &[Activity]) -> bool {
    let mut real = calls.iter().filter(|call| call.reaction().is_none()).map(|call| call.state);
    real.clone().any(|state| state == State::Denied) && !real.any(|state| state == State::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Call, REACT};

    fn round(states: &[(&'static str, State)]) -> bool {
        let calls = states.iter().map(|(name, state)| {
            let emoji = vec![("emoji".to_owned(), "👍".to_owned())];
            let mut call = Activity::new(Ok(Call::known(name, emoji).unwrap()));
            call.state = *state;
            call
        });
        only_denied(&calls.collect::<Vec<_>>())
    }

    #[test]
    fn the_answer_only_waits_when_the_user_left_the_model_with_nothing() {
        assert!(round(&[("run_command", State::Denied)]));
        assert!(round(&[(REACT, State::Done), ("read_file", State::Denied), ("read_file", State::Failed)]));
        assert!(!round(&[("list_dir", State::Done), ("read_file", State::Denied)]), "the list can be told");
        assert!(!round(&[("read_file", State::Failed)]) && !round(&[(REACT, State::Done)]) && !round(&[]));
    }
}
