//! RustingStrata behind the connection: a model in this process, on the graphics card.

mod ahead;
mod answer;
mod checksum;
mod experts;
mod fit;
mod loading;
mod old_pictures;
mod settings;
mod start;
mod starts;
mod turns;
#[cfg(test)]
mod real_model;
#[cfg(test)]
mod real_pictures;
#[cfg(test)]
mod real_long_edits;
#[cfg(test)]
mod real_long_job;
#[cfg(test)]
mod real_tools;
#[cfg(test)]
mod real_speed;
#[cfg(test)]
mod real_waits;
#[cfg(test)]
mod real_react;
#[cfg(test)]
mod real_read_ahead;
#[cfg(test)]
mod real_same;
#[cfg(test)]
mod real_stop_time;
#[cfg(test)]
mod real_continues;
#[cfg(test)]
mod real_start;
#[cfg(test)]
mod real_think;
#[cfg(test)]
mod real_unload;
#[cfg(test)]
mod real_spaces;
#[cfg(test)]
mod real_repeat;

use anvillm_engine_strata::{set_rest, was_stopped, with_model_watched, Config, Loaded, Pictures, ThinkEffort};

use self::answer::Chat;
use self::settings::Settings;
use self::starts::Starts;
use super::{tools_json, Info, Link, Model, Usage};
use crate::effort::{Effort, Offered};
use crate::options::Options;

pub struct Strata {
    settings: Result<Settings, String>,
}

impl Strata {
    /// The model that is named in the user's settings.
    pub fn beside_program() -> Self {
        Self { settings: Settings::beside_program() }
    }
}

impl Model for Strata {
    fn name(&self) -> String {
        match &self.settings {
            Ok(settings) => settings.name(),
            Err(_) => "The model".to_owned(),
        }
    }

    fn run(self: Box<Self>, link: Link) -> Result<(), String> {
        let mut config = self.settings?.config();
        config.tools_json = tools_json();
        let (loading, closing) = (link.loading(), link.loading());
        if !loading(0.0) {
            return Ok(());
        }
        let watch = loading::watch(&link);
        let mut pictures = Pictures::new(&config, link.looking());
        let first = config.clone();
        // The start text is read before the first question, or taken from the file of an earlier start.
        let ready = |loaded: &mut Loaded| {
            let mut starts = Starts::default();
            if closing(0.9) {
                let config = Config { effort: effort(offered(loaded).nearest(Effort::default())), ..first.clone() };
                starts.go_to(loaded, &config, &|| !closing(0.9))?;
            }
            Ok(starts)
        };
        let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_model_watched(&first, watch, ready, move |loaded, starts| {
                let board = link.experts();
                experts::describe(&board, loaded.shape);
                let efforts = offered(&loaded);
                config.effort = effort(efforts.nearest(Effort::default()));
                pictures.for_model(loaded.width);
                let pictures_too = pictures.can_see() && loaded.family.picture_marks().is_some();
                let info = Info { context_tokens: config.context, pictures: pictures_too, efforts };
                let mut chat = Chat::new(loaded, starts, pictures, board);
                if !loading(1.0) {
                    return Ok(());
                }
                link.reading_ahead().serve(info, |job| {
                    config.effort = effort(job.request.effort);
                    // The user can turn a tool on or off at any time.
                    config.tools_json = tools_json();
                    // With a mistake in the file, the last good values stay.
                    // They are another model's when one was chosen that is not loaded yet.
                    if let Some(options) = Options::read().ok().filter(|options| settings::are_for(options, &config)) {
                        settings::for_answers(&options, &mut config);
                    }
                    set_rest(config.rest);
                    match job.ahead {
                        true => chat.read_ahead(&config, job).map(|()| Usage::default()),
                        false => chat.answer(&config, job),
                    }
                    .map_err(answer_problem)
                });
                Ok(())
            })
            .or_else(|problem| if was_stopped(&problem) { Ok(()) } else { Err(start_problem(problem, &first)) })
        }));
        match worked {
            Ok(result) => result,
            // A caught panic: nothing on the card can be trusted any more, so the model is let go.
            Err(_) => Err("The engine had an internal error. Please reload the model.".to_owned()),
        }
    }
}

/// The thinking levels of the model, and the one it starts with.
fn offered(loaded: &Loaded) -> Offered {
    let efforts = Offered::those(|one| loaded.family.efforts().contains(&effort(one)));
    if loaded.thinks_unasked { efforts } else { efforts.usually(Effort::Off) }
}

fn effort(effort: Effort) -> ThinkEffort {
    match effort {
        Effort::XHigh => ThinkEffort::XHigh,
        Effort::Usual | Effort::High => ThinkEffort::High,
        Effort::Low => ThinkEffort::Low,
        Effort::Off => ThinkEffort::Off,
    }
}

/// The problem with all its causes, on one line because the window shows it in one.
fn explain(problem: impl std::fmt::Display) -> String {
    format!("{problem:#}").replace('\n', " ")
}

/// One plain sentence when the graphics card ran out of room during an answer.
fn answer_problem(problem: anyhow::Error) -> String {
    if anvillm_engine_strata::is_full(&problem) {
        "the GPU ran out of memory (VRAM). Reload the model".to_owned()
    } else {
        explain(problem)
    }
}

/// What helps when the graphics card ran out of room while loading, also with less on it, or can't be used at all.
fn start_problem(problem: anyhow::Error, config: &Config) -> String {
    if anvillm_engine_strata::is_full(&problem) {
        let smaller = match config.expert_mib {
            Some(_) => "set \"VRAM for experts\" to a smaller number or leave it empty",
            None => "choose a shorter \"Context length\"",
        };
        // The cause says how much was missing, for whoever reports it.
        format!(
            "The GPU ran out of memory (VRAM). Close other programs that use it, or {smaller} in Settings, then reload the model. ({})",
            explain(problem.root_cause())
        )
    } else {
        anvillm_engine_strata::card_problem(&problem, config).unwrap_or_else(|| explain(problem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_card_says_what_helps_and_what_was_missing() {
        let full = || anyhow::anyhow!("out of memory: 28 MiB requested\nwith 270 MiB").context("the model did not fit");
        let said = |expert_mib| start_problem(full(), &Config { expert_mib, ..Config::default() });
        assert!(said(None).contains("\"Context length\"") && !said(None).contains("VRAM for experts"));
        assert!(said(Some(7000)).contains("\"VRAM for experts\""));
        assert!(said(None).ends_with("(out of memory: 28 MiB requested with 270 MiB)"), "{}", said(None));
    }
}
