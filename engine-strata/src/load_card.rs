//! Puts the model on the graphics card.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rusting_strata::backend;
use rusting_strata::gguf::Gguf;
use rusting_strata::gpu_model::{gpu_weight_types, GpuModel};
use rusting_strata::model::Model;

use crate::free_vram::free_vram_mib;
use crate::load::SWAP_EVERY;
use crate::tries::Tries;
use crate::{smaller_parts, Config};

/// What was done before, for the debug lines.
pub struct Before {
    pub begin: Instant,
    pub file: Duration,
    pub model: Duration,
    /// Bytes of the file's names and tables.
    pub names: usize,
    /// What was free of the card, in MiB.
    pub free_mib: Option<usize>,
}

pub fn load<'m>(
    config: &Config,
    file: &Gguf,
    model: &'m Model<'m>,
    before: &Before,
    tries: &mut Tries,
) -> Result<GpuModel<'m>> {
    let debug = std::env::var_os("ANVILLM_DEBUG_TIMING").is_some();
    let mut cuda_before: Option<usize> = None;
    let (mut open_time, mut gpu_time) = (Duration::ZERO, Duration::ZERO);
    // A model without the part for guessing has nothing to guess with, and some refuse to be asked.
    let drafts = if model.cfg.n_nextn > 0 { config.drafts } else { 0 };
    let mut gpu = smaller_parts::load(config.chunk, model.cfg.is_moe(), |chunk| {
        tries.load(|now| {
            let started = Instant::now();
            let cards = backend::open_all(Some("cuda"), &[0])?;
            cuda_before = cards.first().and_then(|card| card.mem_info().ok()).map(|(free, _)| free >> 20);
            for card in &cards {
                card.preflight(&gpu_weight_types(file), false)?;
            }
            open_time = started.elapsed();
            // Would refuse everything that comes after the experts, when they fill the card on purpose.
            backend::set_margin_floor(now.careful);
            let free = [now.free_mib << 20];
            let started = Instant::now();
            let loaded = GpuModel::load_split_from(model, cards, config.context, chunk, &free, None, drafts, 1, None, 0)
                .context("the model did not fit on the GPU");
            gpu_time = started.elapsed();
            loaded
        })
    })?;
    if debug {
        let (now, free_after) = (tries.now(), free_vram_mib());
        let (built, stash, parked) = gpu.host_memory();
        let mib = |bytes: usize| bytes as f64 / 1048576.0;
        eprintln!(
            "[mem] built {:.1} MiB, system-prompt stash {:.1} MiB, parked {:.1} MiB; GGUF metadata strings about {:.1} MiB",
            mib(built), mib(stash), mib(parked), mib(before.names),
        );
        eprintln!(
            "[load] file {:.2} s, model {:.2} s, cards {:.2} s, gpu {:.2} s, total {:.2} s",
            before.file.as_secs_f64(), before.model.as_secs_f64(), open_time.as_secs_f64(),
            gpu_time.as_secs_f64(), before.begin.elapsed().as_secs_f64(),
        );
        eprintln!(
            "[room] free before {:?} MiB (nvidia-smi), cuda heap free before {cuda_before:?} MiB, \
             first {:?} MiB, used {:?} MiB, kept free {} MiB, fixed {}, tries {}, free after {free_after:?} MiB",
            before.free_mib, tries.first().room, now.room, now.free_mib, config.expert_mib.is_some(), tries.count(),
        );
    }
    gpu.short = 32;
    gpu.cache_ram = config.kept_chats_mib << 20;
    // No host copy of the system-prompt stash (64 MiB): the start file restores it when a prompt
    // cannot continue the state in the card.
    gpu.host_stash_off = true;
    // Quick swaps, and the last answer's hot experts are kept while a
    // prompt is read. Best after long texts and for several tools in a row.
    gpu.adapt_every = SWAP_EVERY;
    gpu.adapt_swaps = 64;
    gpu.keep_decode_set = true;
    Ok(gpu)
}
