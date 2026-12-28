//! AnviLLM's second engine: RustingStrata in this process, without any window.
//!
//! Uses RustingStrata by Vasyl Trefilov.

pub mod card_code;
mod card_problem;
mod config;
mod experts;
pub mod families;
mod free_vram;
mod load;
mod load_card;
mod loading;
mod measured;
pub mod model_files;
pub mod no_driver;
mod nvrtc_beside;
mod picture_prompt;
mod pictures;
mod power;
mod prompt;
mod read;
mod rest;
mod room;
mod runner;
#[cfg(test)]
mod same_prompt;
mod sampler;
mod smaller_parts;
#[cfg(test)]
mod small_model;
mod start_file;
#[cfg(test)]
mod table_beside;
pub mod table_file;
pub mod think_limit;
mod threads;
mod tries;
pub mod untrusted;
mod write;

pub use card_problem::card_problem;
pub use config::{Config, RunOn, ThinkEffort};
pub use families::Family;
pub use experts::{report as report_experts, watcher, ExpertPlace, ExpertUse};
pub use load::{open_gguf, tokenizer_from_file, with_model, with_model_watched, Loaded};
pub use loading::{was_stopped, Step as LoadingStep};
pub use rusting_strata::copy_guess::CopyGuesses;
pub use rusting_strata::gguf::Gguf;
pub use rusting_strata::tokenizer::Tokenizer;
pub use pictures::{PictureId, Pictures};
pub use prompt::{start_text, Exact, Prompt, Role, Scribe, Turn};
pub use read::{read, Read};
pub use rest::{set_rest, ECO};
pub use room::is_full;
pub use sampler::sampler;
pub use start_file::{read_and_save, restore};
pub use runner::{Counts, Runner};
pub use write::{Step, Writer, Written};
