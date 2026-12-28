//! One answer after the other, with what the model still knows of the chat.

use std::sync::Arc;

use anvillm_engine_strata::{self as strata, Config, Loaded, Pictures, Prompt, Read, Scribe, ThinkEffort, Turn, Writer};
use anyhow::Result;

use super::fit::Fit;
use super::turns::Conversation;
use super::starts::Starts;
use super::{experts, old_pictures};
use crate::engine::{Job, Usage};
use crate::experts::ExpertBoard;

/// Tokens that stay free at the end of the context.
const HEADROOM: usize = 64;

/// Tokens that a long chat leaves free for the answer, as many as with the old engine. But a limit
/// for answers as large as the context would leave no room for the chat.
fn for_the_answer(config: &Config) -> usize {
    let most = match config.max_tokens {
        0 => (config.context / 4).max(512).min(config.context.saturating_sub(192)),
        most => most,
    };
    most.min(config.context / 2).max(HEADROOM) + 16
}

pub struct Chat<'l, 'm> {
    loaded: Loaded<'l, 'm>,
    pub(super) scribe: Scribe<'l>,
    starts: Starts,
    pub(super) conversation: Conversation,
    pub(super) fit: Fit,
    pub(super) pictures: Pictures,
    board: Arc<ExpertBoard>,
}

fn pictures_in(turns: &[crate::engine::Turn]) -> usize {
    turns.iter().map(|turn| turn.pictures.len()).sum()
}

impl<'l, 'm> Chat<'l, 'm> {
    /// `starts`: with the start text that the model already knows.
    pub fn new(loaded: Loaded<'l, 'm>, starts: Starts, pictures: Pictures, board: Arc<ExpertBoard>) -> Self {
        let scribe = Scribe::new(loaded.family, loaded.tokenizer);
        let (conversation, fit) = (Conversation::default(), Fit::default());
        Self { loaded, scribe, starts, conversation, fit, pictures, board }
    }

    /// Takes the chat over from the window. Gives the start text, the tokens that come on top of the
    /// turns, and the room for all of it.
    pub(super) fn take_up(&mut self, config: &Config, job: &Job) -> Result<(Vec<u32>, usize, usize)> {
        let start = self.starts.tokens(&self.loaded, config)?;
        self.conversation.take_up(&job.request.turns, &mut |picture| self.pictures.add(picture))?;
        let tokens = |id| self.pictures.tokens(id);
        old_pictures::drop_old(self.conversation.turns_mut(), config.context, &tokens);
        let fixed = start.len() + self.scribe.opening(config.effort != ThinkEffort::Off)?.len();
        Ok((start, fixed, config.context.saturating_sub(for_the_answer(config))))
    }

    /// How much of the prompt it still knows.
    pub(super) fn known(&self, prompt: &Prompt) -> usize {
        self.loaded.runner.known(prompt)
    }

    /// Reads what is new of the prompt. `None` when it was stopped.
    pub(super) fn read(&mut self, config: &Config, prompt: &Prompt, job: &Job) -> Result<Option<Read>> {
        let stopped = || job.stopped();
        job.reading(0, 1);
        self.starts.go_back_for(&mut self.loaded, config, prompt, &stopped)?;
        if job.stopped() {
            return Ok(None);
        }
        let runner = &mut *self.loaded.runner;
        let progress = |done, total| job.reading(done, total);
        match prompt.shown {
            Some(_) => self.pictures.read(runner, prompt, &stopped, &progress),
            None => strata::read(runner, prompt, &stopped, &progress),
        }
    }

    pub fn answer(&mut self, config: &Config, job: &Job) -> Result<Usage> {
        let (start, fixed, room) = self.take_up(config, job)?;
        let thinking = config.effort != ThinkEffort::Off;
        let (tokenizer, family) = (self.loaded.tokenizer, self.loaded.family);
        let size = |turn: &Turn| self.scribe.size(turn, &self.pictures);
        let turns = self.fit.fit(self.conversation.turns(), fixed, room, &size)?;
        let prompt = self.scribe.build(&start, &turns, thinking, &self.pictures)?;
        let length = prompt.tokens.len();
        let Some(read) = self.read(config, &prompt, job)? else {
            return Ok(Usage::default());
        };
        let stopped = || job.stopped();
        let runner = &mut *self.loaded.runner;
        let copies = self.loaded.copies.as_mut();
        let copies = copies.map(|copies| copies.for_reply(prompt.real_tokens()));
        job.starts_thinking(thinking);

        let room = config.context.saturating_sub(HEADROOM + length);
        let most = if config.max_tokens == 0 { room } else { room.min(config.max_tokens) };
        let mut sampler = strata::sampler(config, family, tokenizer);
        let mut watch = experts::watcher(self.board.clone());
        let mut text = String::new();
        let mut show = |piece: &str| {
            text += piece;
            job.write(piece);
        };
        let mut for_window = family.for_window();
        let before = runner.counts();
        let written = Writer { runner: &mut *runner, family, tokenizer, sampler: &mut sampler, copies, watch: &mut watch }.write(
            &read.logits,
            most,
            thinking,
            &stopped,
            &mut |piece| match &mut for_window {
                Some(form) => show(&form.push(piece)),
                None => show(piece),
            },
        )?;
        if let Some(form) = &mut for_window {
            show(&form.finish());
        }
        strata::report_experts(before, runner);
        if std::env::var_os("ANVILLM_DEBUG_TIMING").is_some() {
            eprintln!("[mem] {}", runner.memory());
        }
        // The time for a picture would make a wrong speed.
        let looked = job.request.turns.last().is_some_and(|turn| !turn.pictures.is_empty());
        let usage = Usage {
            read: (!looked).then_some((read.new, read.time)),
            written: written.tokens.len(),
            writing: written.time,
            context: length + written.tokens.len(),
            cut: written.cut,
            unseen: pictures_in(&job.request.turns).saturating_sub(prompt.shown.as_ref().map_or(0, |shown| shown.ids.len())),
        };
        // A stop or token limit inside the thoughts leaves them open; write.rs closed them.
        self.conversation.keep(thinking, &text, written.tokens, written.thoughts_closed);
        Ok(usage)
    }
}
