//! Reads what is new of a prompt.

use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use rusting_strata::term;

use crate::prompt::Prompt;
use crate::rest::Rests;
use crate::runner::{Between, Runner};

pub struct Read {
    /// One number for each word of the model: how well it fits next.
    pub logits: Vec<f32>,
    /// Tokens that were really read, without those it still knew.
    pub new: usize,
    pub time: Duration,
}

/// `progress` gets the tokens read and the tokens to read. `None` when it was stopped.
pub fn read(
    runner: &mut dyn Runner,
    prompt: &Prompt,
    stopped: &dyn Fn() -> bool,
    progress: &dyn Fn(usize, usize),
) -> Result<Option<Read>> {
    run(prompt.tokens.len(), stopped, progress, |between| runner.read(prompt, between))
}

/// `prefill` gives the numbers for the next word and the tokens that it still knew.
pub(crate) fn run(
    total: usize,
    stopped: &dyn Fn() -> bool,
    progress: &dyn Fn(usize, usize),
    prefill: impl FnOnce(Between) -> Result<(Vec<f32>, usize)>,
) -> Result<Option<Read>> {
    let _awake = crate::power::awake();
    let begin = Instant::now();
    let mut rests = Rests::begin();
    // It is asked between two chunks only.
    let mut between = |read: Option<(usize, usize)>| {
        if let Some((known, done)) = read {
            progress(done, total.saturating_sub(known));
        }
        rests.rest(stopped);
        if stopped() {
            bail!("stopped");
        }
        Ok(())
    };
    term::reuse_reset();
    progress(0, total);
    match prefill(&mut between) {
        Ok((logits, known)) => {
            progress(total - known, total - known);
            let time = begin.elapsed();
            if std::env::var_os("ANVILLM_DEBUG_TIMING").is_some() {
                eprintln!("[read] {total} tokens, {known} known, {} new, {:.2} s", total - known, time.as_secs_f64());
            }
            Ok(Some(Read { logits, new: total - known, time }))
        }
        Err(_) if stopped() => Ok(None),
        Err(problem) => Err(problem),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pieces of work of 60 ms, with a rest between them in Eco. The result is the same.
    #[test]
    fn eco_rests_between_two_chunks() {
        let work = Duration::from_millis(60);
        let read = || {
            let read = run(2, &|| false, &|_, _| {}, |between| {
                std::thread::sleep(work);
                between(Some((0, 1)))?;
                std::thread::sleep(work);
                Ok((vec![1.0], 0))
            });
            read.unwrap().unwrap()
        };
        crate::set_rest(crate::ECO);
        let eco = read();
        crate::set_rest(0);
        let standard = read();
        assert!(eco.time >= work * 5 / 2, "{:?}", eco.time);
        assert_eq!((eco.logits, eco.new), (standard.logits, standard.new));
    }
}
