//! Loads the model and lends it out. RustingStrata's model borrows the open file, so everything
//! stays on this function's stack, on one thread, until the caller is done.

use std::path::Path;
use std::time::Instant;

use anyhow::{ensure, Result};
use rusting_strata::copy_guess::CopyGuesses;
use rusting_strata::gguf::{Gguf, MoeOptions};
use rusting_strata::model::Model;
use rusting_strata::tokenizer::Tokenizer;
use rusting_strata::{cpu_worker, cuda, host_attn};

use crate::families::{self, Family};
use crate::free_vram::free_vram_mib;
use crate::load_card::{self, Before};
use crate::loading::{self, Step};
use crate::runner::{on_processor, Processor, Runner};
use crate::tries::Tries;
use crate::{card_code, measured, table_file, threads, Config};

/// What a loaded model is made of.
pub struct Loaded<'l, 'm> {
    pub runner: &'l mut (dyn Runner + 'm),
    pub tokenizer: &'l Tokenizer,
    /// How to talk to it.
    pub family: &'static dyn Family,
    /// Whether its maker lets it think when nobody has said a word about it. Small models often don't.
    pub thinks_unasked: bool,
    /// Its layers, and the experts in each.
    pub shape: (usize, usize),
    /// Guesses copied from the chat, when they are switched on. Not on the processor.
    pub copies: Option<CopyGuesses>,
    /// Numbers for each token, which a file for pictures has to give as well.
    pub width: usize,
}

/// Only the model's step for a word and its guess is recorded as a CUDA graph. That is nearly all of
/// the gain for 15 MiB of RAM; recording everything took up to 180 MiB.
const GRAPH_FOR: &str = "main2";
/// RustingStrata's pinned staging ring is 64 MiB; 8 MiB keeps expert copies moving and leaves
/// the rest of the RAM to the laptop.
const RING_MIB: &str = "8";
/// Threads that wait sleep instead of spinning: half the processor load, and faster, because the
/// others get higher clocks.
const QUIET: [(&str, &str); 2] = [("STRATA_QUIET_WAIT", "1"), ("STRATA_CUDA_WAIT", "blocking")];

/// Experts are swapped after every step (a word and its guess) instead of every 8 tokens, but only for
/// clearly more needed ones: they are on the card sooner, with little more copying.
pub(crate) const SWAP_EVERY: usize = 2;
const SWAP_RULE: &str = "0.95 2 3";

/// RustingStrata reads these from the environment while it loads. Call it once, before anything
/// else of it.
fn prepare(config: &Config) {
    std::env::remove_var("STRATA_NO_GRAPH");
    std::env::set_var("STRATA_GRAPH_FOR", GRAPH_FOR);
    std::env::set_var("STRATA_SWAP_RULE", format!("{SWAP_EVERY} {SWAP_RULE}"));
    std::env::set_var("STRATA_RING_MIB", RING_MIB);
    // Guessing ahead in chats with pictures (`gpu_model/picture_guess.rs`). 0 to compare with how it was.
    if std::env::var_os("STRATA_PICTURE_GUESS").is_none() {
        std::env::set_var("STRATA_PICTURE_GUESS", "1");
    }
    // More threads that copy to the card gave 0.3 % prefill, so one does it. Unless one compares.
    if std::env::var_os("STRATA_COPY_THREADS").is_none() {
        std::env::set_var("STRATA_COPY_THREADS", "1");
    }
    for (name, value) in QUIET {
        std::env::set_var(name, value);
    }
    std::env::set_var("STRATA_KV_K", &config.cache_type_k);
    std::env::set_var("STRATA_KV_V", &config.cache_type_v);
    std::env::remove_var("STRATA_KV");
    std::env::remove_var("STRATA_KV_Q8");
    if config.cache_type_k == config.cache_type_v {
        std::env::set_var("STRATA_KV", &config.cache_type_k);
    }
    if config.cache_type_k == "q8" || config.cache_type_v == "q8" {
        std::env::set_var("STRATA_KV_Q8", "1");
    }
    std::env::set_var("STRATA_NO_UPDATE_CHECK", "1");
    card_code::look_beside_program();
    std::env::remove_var("STRATA_SPEC_SNAP");
    host_attn::set_kv_host(None);
    cpu_worker::set_tail_skip(0);
}

/// How the loader opens the GGUF file.
const OPENING: MoeOptions = MoeOptions {
    arena: false,
    pin: false,
    prefill_cpu: false,
    cpu_frac: None,
    host_share: 0,
    no_fused: false,
    defer_preload: false,
};

/// The GGUF file opened the way the loader opens it, without the graphics card.
pub fn open_gguf(path: &Path) -> Result<Gguf> {
    Gguf::open_with_moe_options(path, OPENING)
}

/// The tokenizer alone, without the graphics card: for tests that compare prompts.
pub fn tokenizer_from_file(path: &Path) -> Result<Tokenizer> {
    Ok(Tokenizer::from_gguf(&open_gguf(path)?)?)
}

/// String bytes held in the GGUF metadata, tokenizer tables included.
fn meta_strings_bytes(file: &Gguf) -> usize {
    fn value(v: &rusting_strata::gguf::Value) -> usize {
        match v {
            rusting_strata::gguf::Value::Str(s) => s.len() + 24,
            rusting_strata::gguf::Value::Arr(a) => a.iter().map(value).sum::<usize>() + a.len() * 32,
            _ => 0,
        }
    }
    file.meta.values().map(value).sum()
}

/// Loads the model and calls `work` with it. Everything is given back when `work` returns.
pub fn with_model<T: Send>(config: &Config, work: impl FnOnce(Loaded<'_, '_>) -> Result<T> + Send) -> Result<T> {
    with_model_watched(config, |_| true, |_| Ok(()), |loaded, ()| work(loaded))
}

/// The same, and `watch` hears how loading goes on. When it answers `false`, loading is given up
/// (`loading.rs`). `ready` makes the first use of the model, and `work` gets what it returns. When the graphics
/// card is too full for that, the model is loaded again with less on it, and `ready` is called again.
pub fn with_model_watched<T: Send, R>(
    config: &Config,
    watch: impl Fn(Step) -> bool + Send + 'static,
    ready: impl FnMut(&mut Loaded<'_, '_>) -> Result<R> + Send,
    work: impl FnOnce(Loaded<'_, '_>, R) -> Result<T> + Send,
) -> Result<T> {
    ensure!(config.model.is_file(), "the model file was not found");
    prepare(config);
    crate::rest::set_rest(config.rest);
    threads::with(config.threads, || load(config, watch, ready, work))
}

fn load<T, R>(
    config: &Config,
    watch: impl Fn(Step) -> bool + 'static,
    mut ready: impl FnMut(&mut Loaded<'_, '_>) -> Result<R>,
    work: impl FnOnce(Loaded<'_, '_>, R) -> Result<T>,
) -> Result<T> {
    let debug = std::env::var_os("ANVILLM_DEBUG_TIMING").is_some();
    let awake = crate::power::awake();
    let begin = Instant::now();
    let mut file = table_file::open(config, OPENING)?;
    let file_time = begin.elapsed();
    let family = families::of(&file)?;
    let thinks_unasked = families::thinks_unasked(&file);
    let tokenizer = Tokenizer::from_gguf(&file)?;
    // The tokenizer holds what it needs; the merge and type tables are not read again.
    file.forget_tokenizer_extras();
    let processor = on_processor(config, || cuda::usable::usable(0));
    let started = Instant::now();
    let model = Model::load_with_matvec(&file, None, &[], processor)?;
    let (shape, width) = ((model.cfg.n_layer, model.cfg.n_expert), model.cfg.n_embd);
    let model_time = started.elapsed();
    let _watching = loading::tell(watch);
    if processor {
        let mut runner = Processor::new(&model);
        if debug {
            eprintln!("[load] on the processor, file {:.2} s, model {:.2} s", file_time.as_secs_f64(), model_time.as_secs_f64());
        }
        drop(awake);
        let mut loaded = Loaded { runner: &mut runner, tokenizer: &tokenizer, family, thinks_unasked, shape, copies: None, width };
        let first = ready(&mut loaded)?;
        return work(loaded, first);
    }
    let free_mib = free_vram_mib();
    let before = Before { begin, file: file_time, model: model_time, names: meta_strings_bytes(&file), free_mib };
    let mut tries = Tries::new(config, model.cfg.is_moe(), measured::rest(config), free_mib);
    let (mut runner, first) = loop {
        let mut runner = load_card::load(config, &file, &model, &before, &mut tries)?;
        let mut loaded = Loaded { runner: &mut runner, tokenizer: &tokenizer, family, thinks_unasked, shape, copies: None, width };
        match ready(&mut loaded) {
            Ok(first) => break (runner, first),
            Err(problem) if tries.next_after_loading(&problem) => {}
            Err(problem) => return Err(problem),
        }
    };
    drop((_watching, awake));
    let copies = config.copy_guesses.then(|| CopyGuesses::new(tokenizer.eos_ids(), model.cfg.n_vocab));
    let result = work(Loaded { runner: &mut runner, tokenizer: &tokenizer, family, thinks_unasked, shape, copies, width }, first);
    runner.finish();
    result
}
