//! What the engine needs to know, without a word about the window's settings.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThinkEffort {
    Off,
    Low,
    High,
    XHigh,
}

impl ThinkEffort {
    /// For the names of files. What a model reads is its family's.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }
}

/// Where the model runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RunOn {
    /// On the graphics card. A small model runs on the processor when there is no card for it.
    #[default]
    Automatic,
    Card,
    Processor,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub model: PathBuf,
    /// The file with the PLE table, when it is not found by its name (`table_file`).
    pub ple: Option<PathBuf>,
    pub mmproj: Option<PathBuf>,
    pub run_on: RunOn,
    /// Look at pictures on the card; the processor takes much longer.
    pub pictures_on_card: bool,
    /// Most tokens for a picture. `None`: as the model says.
    pub picture_tokens: Option<usize>,
    pub context: usize,
    /// `f16`, `q8`, `q5` or `q4`.
    pub cache_type_k: String,
    pub cache_type_v: String,
    /// Tokens that are read in one go.
    pub chunk: usize,
    /// Tokens to guess ahead, 0 is off.
    pub drafts: usize,
    /// Also guess what the chat already holds, where that is faster (`copy_guess` in RustingStrata).
    pub copy_guesses: bool,
    pub threads: usize,
    /// Rest after each piece of work, in percent of its time (`rest.rs`). 0 is none.
    pub rest: usize,
    /// Room for experts on the card. `None`: automatic (see `room.rs`).
    pub expert_mib: Option<usize>,
    /// Graphics memory that stays free, when RustingStrata decides.
    pub free_vram_mib: usize,
    /// RAM for the states of other chats.
    pub kept_chats_mib: usize,
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: usize,
    pub repeat_penalty: f32,
    pub repeat_last_n: i32,
    /// 0: what is left of the context.
    pub max_tokens: usize,
    pub effort: ThinkEffort,
    pub tools_json: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: PathBuf::new(),
            ple: None,
            mmproj: None,
            run_on: RunOn::Automatic,
            pictures_on_card: true,
            picture_tokens: None,
            context: 32_768,
            cache_type_k: "q8".into(),
            cache_type_v: "q8".into(),
            chunk: 2048,
            drafts: 1,
            copy_guesses: true,
            threads: 6,
            rest: 0,
            expert_mib: None,
            free_vram_mib: 512,
            kept_chats_mib: 0,
            temperature: 0.6,
            top_p: 0.95,
            top_k: 40,
            repeat_penalty: 1.05,
            repeat_last_n: 64,
            max_tokens: 0,
            effort: ThinkEffort::High,
            tools_json: String::new(),
        }
    }
}
