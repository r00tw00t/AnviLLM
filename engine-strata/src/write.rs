//! Writes an answer, token by token.

use std::time::{Duration, Instant};

use anyhow::Result;
use rusting_strata::copy_guess::CopyGuesses;
use rusting_strata::ops::Sampler;
use rusting_strata::tokenizer::Tokenizer;

use crate::families::Family;
use crate::rest::Rests;
use crate::runner::Runner;
use crate::think_limit::{
    think_budget_action_with_cap, think_cap_threshold, update_think_state, ThinkBudgetAction,
};

#[derive(Default, Debug)]
pub struct Written {
    /// Every token of the answer, without the one that ends it.
    pub tokens: Vec<u32>,
    pub time: Duration,
    /// Guessed, and guessed right.
    pub drafts: (usize, usize),
    /// The answer was cut off inside its thoughts and their end was forced into the state.
    pub thoughts_closed: bool,
    /// There was no room for the rest.
    pub cut: bool,
}

pub struct Writer<'w, 'm> {
    pub runner: &'w mut (dyn Runner + 'm),
    pub family: &'w dyn Family,
    pub tokenizer: &'w Tokenizer,
    pub sampler: &'w mut Sampler,
    /// Guesses copied from the chat, if they are on. It knows the prompt already (`CopyGuesses::for_reply`).
    pub copies: Option<&'w mut CopyGuesses>,
    /// Called before and after each step of the model, for the brain.
    pub watch: &'w mut dyn FnMut(&mut (dyn Runner + 'm), Step),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Before,
    After,
}

impl Writer<'_, '_> {
    pub fn write(
        &mut self,
        logits: &[f32],
        most: usize,
        thinking: bool,
        stopped: &dyn Fn() -> bool,
        piece: &mut dyn FnMut(&str),
    ) -> Result<Written> {
        let _awake = crate::power::awake();
        let begin = Instant::now();
        let before = self.runner.drafts();
        let ends = self.tokenizer.eos_ids();
        let thoughts = self.family.thoughts().filter(|_| thinking);
        let thinking = thoughts.is_some();
        let encode = |text: Option<&str>| text.map_or(Ok(Vec::new()), |text| self.tokenizer.encode(text));
        let close = encode(thoughts.map(|thoughts| thoughts.close))?;
        let open = encode(thoughts.map(|thoughts| thoughts.open))?;
        let close_len = encode(thoughts.map(|thoughts| thoughts.limit))?.len();
        let cap = think_cap_threshold(most, close_len.max(1));
        // `fed`: tokens the model has taken in. `row`: where the last one lies in its last step.
        let (mut out, mut fed) = (Vec::new(), Vec::new());
        let (mut row, mut shown, mut ended, mut cut) = (0, 0, false, false);
        let (mut in_think, mut thinking_seen) = (thinking, thinking);
        let (mut nudged, mut capped) = (false, false);
        let mut next = if most > 0 { self.sampler.pick(logits)? as u32 } else { return Ok(Written::default()) };
        let mut rests = Rests::begin();
        'steps: while !ends.contains(&next) {
            // The first token goes out before the step that feeds it.
            if out.is_empty() {
                out.push(next);
                update_think_state(&out, &open, &close, &mut in_think, &mut thinking_seen);
                self.show(&out, &mut shown, piece)?;
            }
            if !fed.is_empty() && out.len() < most {
                rests.rest(stopped);
            }
            if stopped() {
                break;
            }
            if out.len() >= most {
                cut = true;
                break;
            }
            let first = usize::from(fed.is_empty());
            let left = most - out.len();
            let guesses = left.saturating_sub(1 - first);
            (self.watch)(self.runner, Step::Before);
            let step = match &mut self.copies {
                Some(copies) => self.runner.copy_step(copies, next, row, left, guesses, self.sampler),
                None => self.runner.step(next, row, guesses, self.sampler),
            };
            (self.watch)(self.runner, Step::After);
            let (taken, after, last) = step?;
            (next, row) = (after, last);
            fed.extend_from_slice(&taken);
            for token in taken.into_iter().skip(first) {
                if ends.contains(&token) {
                    ended = true;
                    break 'steps;
                }
                if out.len() == most {
                    cut = true;
                    break 'steps;
                }
                out.push(token);
                update_think_state(&out, &open, &close, &mut in_think, &mut thinking_seen);
                self.show(&out, &mut shown, piece)?;
            }
            if let Some(thoughts) = thoughts.filter(|_| thinking_seen && in_think && !stopped()) {
                let action = think_budget_action_with_cap(out.len(), most, cap, nudged, capped, in_think);
                if let Some(action) = action {
                    let at = out.len();
                    let text = match action {
                        ThinkBudgetAction::Nudge => thoughts.hint,
                        ThinkBudgetAction::Cap => thoughts.limit,
                    };
                    let tokens = self.tokenizer.encode(text)?;
                    if !tokens.is_empty() && tokens.len() <= most - out.len() {
                        let next_logits = self.force(&tokens, &mut row)?;
                        fed.extend_from_slice(&tokens);
                        for &token in &tokens {
                            self.sampler.note(token as usize);
                        }
                        for &token in &tokens {
                            out.push(token);
                            update_think_state(&out, &open, &close, &mut in_think, &mut thinking_seen);
                        }
                        self.show(&out, &mut shown, piece)?;
                        // `spec_step` had already chosen `next`; pick again from the forced state.
                        next = self.sampler.pick(&next_logits)? as u32;
                        if std::env::var_os("ANVILLM_DEBUG_TIMING").is_some() {
                            eprintln!("[think] {} at {} of {} ({} tokens)", match action {
                                ThinkBudgetAction::Nudge => "nudge",
                                ThinkBudgetAction::Cap => "cap",
                            }, at, most, tokens.len());
                        }
                    }
                    match action {
                        ThinkBudgetAction::Nudge => nudged = true,
                        ThinkBudgetAction::Cap => {
                            capped = true;
                            in_think = false;
                        }
                    }
                }
            }
        }
        // Stopped or out of room inside the thoughts: close them as the old engine does, forcing
        // the tokens into the state so the next prompt can go on from the exact tokens.
        let mut thoughts_closed = false;
        let unfinished = match thoughts.filter(|_| !ended && !out.is_empty()) {
            Some(thoughts) if !self.tokenizer.decode(&out)?.contains(thoughts.close) => Some(thoughts.stopped),
            _ => None,
        };
        if let Some(stopped) = unfinished {
            let close = self.tokenizer.encode(stopped)?;
            self.force(&close, &mut row)?;
            fed.extend_from_slice(&close);
            out.extend_from_slice(&close);
            thoughts_closed = true;
        }
        self.keep(&fed, row, out.len(), ended)?;
        let after = self.runner.drafts();
        let drafts = (after.0 - before.0, after.1 - before.1);
        if std::env::var_os("ANVILLM_DEBUG_TIMING").is_some() {
            eprintln!("[drafts] guessed {}, right {}", drafts.0, drafts.1);
        }
        Ok(Written { tokens: out, time: begin.elapsed(), drafts, thoughts_closed, cut })
    }

    /// Lets the model take in tokens that it did not choose. Returns its numbers after the last one.
    fn force(&mut self, tokens: &[u32], row: &mut usize) -> Result<Vec<f32>> {
        let mut logits = Vec::new();
        // One at a time, so that the brain sees each step.
        for &token in tokens {
            (self.watch)(self.runner, Step::Before);
            let step = self.runner.force(token, row);
            (self.watch)(self.runner, Step::After);
            logits = step?;
        }
        if let Some(copies) = &mut self.copies {
            copies.push(tokens);
        }
        Ok(logits)
    }

    /// Shows what is new once it ends on a whole letter: one letter can be several tokens.
    fn show(&self, out: &[u32], shown: &mut usize, piece: &mut dyn FnMut(&str)) -> Result<()> {
        let text = self.tokenizer.decode(&out[*shown..])?;
        if !text.ends_with('\u{FFFD}') {
            piece(&text);
            *shown = out.len();
        }
        Ok(())
    }

    /// Lets the next message go on from here, without reading this answer again.
    fn keep(&mut self, fed: &[u32], row: usize, written: usize, ended: bool) -> Result<()> {
        let kept = if ended { written + 1 } else { written.min(fed.len()) };
        self.runner.keep(fed, row, fed.len() - kept.min(fed.len()))
    }
}
