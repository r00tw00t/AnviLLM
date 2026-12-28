//! The PLE table of a model (the "n-gram table") in a file that the user has chosen, wherever it lies and
//! whatever it is called. RustingStrata opens it; here is what is checked before, and which files are used.
//! Files are only read, never changed.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use rusting_strata::gguf::{logical_dims, Gguf, MoeOptions, Value};
use rusting_strata::quant::GgmlType;

use crate::{model_files, Config};

const TABLE: &str = "per_layer_token_embd.weight";

/// A value of the model's own kind, like `qwen4exp.ple.head_offsets`.
fn value<'a>(file: &'a Gguf, name: &str) -> Option<&'a Value> {
    let kind = file.meta.get("general.architecture")?.as_str()?;
    file.meta.get(&format!("{kind}.{name}"))
}

fn numbers(file: &Gguf, name: &str) -> Option<Vec<u64>> {
    value(file, name)?.as_arr()?.iter().map(Value::as_u64).collect()
}

fn needs_table(model: &Gguf) -> bool {
    value(model, "ple.heads_per_ngram").is_some()
}

/// Whether this kind of model has a PLE table. `None`: the file can't be read.
pub fn uses_table(model: &Path) -> Option<bool> {
    Gguf::head(model).ok().map(|model| needs_table(&model))
}

/// Whether the table in `table` can be the one of `model`. It can't be told from two files that fit whether
/// they were made from the same model.
pub fn check(model: &Path, table: &Path) -> Result<()> {
    let name = table.file_name().unwrap_or_default().to_string_lossy().into_owned();
    ensure!(table.is_file(), "The PLE file was not found: {}", table.display());
    let model = Gguf::head(model)?;
    let file = Gguf::head(table).with_context(|| format!("The PLE file {name} can't be used"))?;
    let Some(tensor) = file.tensors.get(TABLE) else {
        bail!("There is no PLE table in {name}. Choose the GGUF file that contains {TABLE}");
    };
    GgmlType::from_u32(tensor.ty).with_context(|| format!("The table in {name} has a format that this engine can't read"))?;
    for list in ["ple.layer_multipliers", "ple.head_offsets", "ple.head_vocab_sizes"] {
        if let (Some(here), Some(there)) = (numbers(&model, list), numbers(&file, list)) {
            ensure!(here == there, "The PLE table in {name} was made for another model ({list} differs)");
        }
    }
    let size = logical_dims(&tensor.dims);
    let (wide, rows) = (size.first().copied().unwrap_or(0), size.get(1).copied().unwrap_or(1));
    if let Some(needed) = value(&model, "embedding_length_per_layer_input").and_then(Value::as_u64) {
        ensure!(wide == needed, "The PLE table in {name} is for another model: its rows have {wide} numbers, this model needs {needed}");
    }
    if let (Some(from), Some(counts)) = (numbers(&model, "ple.head_offsets"), numbers(&model, "ple.head_vocab_sizes")) {
        let needed = from.iter().zip(&counts).map(|(from, count)| from.saturating_add(*count)).max().unwrap_or(0);
        ensure!(rows >= needed, "The PLE table in {name} is for another model: it has {rows} rows, this model needs {needed}");
    }
    Ok(())
}

/// The chosen table, when the model has a use for one.
pub fn chosen(config: &Config) -> Option<&Path> {
    config.ple.as_deref().filter(|_| uses_table(&config.model) != Some(false))
}

/// The part of a split model that the chosen file stands in for: the one that is missing, or else the one with
/// nothing but the table. The same rule as in `Gguf::open_with_ple`.
fn replaced(parts: &[PathBuf]) -> Option<usize> {
    let only_table = |part: &PathBuf| {
        Gguf::head(part).is_ok_and(|file| file.tensors.len() == 1 && file.tensors.contains_key(TABLE))
    };
    let missing = parts.iter().skip(1).position(|part| !part.exists());
    missing.or_else(|| parts.iter().skip(1).position(only_table)).map(|at| at + 1)
}

/// The files with the weights, without the part that the chosen table stands in for, and that table.
fn split(config: &Config) -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut parts = model_files::parts(&config.model);
    let table = chosen(config).map(Path::to_owned);
    if let Some(at) = table.as_ref().and_then(|_| replaced(&parts)) {
        parts.remove(at);
    }
    (parts, table)
}

/// Every file that is read for this model.
pub fn files(config: &Config) -> Vec<PathBuf> {
    let (mut parts, table) = split(config);
    parts.extend(table);
    parts
}

/// The bytes of the files, and those of the chosen table alone. `None` when a file is missing.
pub fn sizes(config: &Config) -> Option<(u64, Option<u64>)> {
    let bytes = |file: &PathBuf| Some(std::fs::metadata(file).ok()?.len());
    let (parts, table) = split(config);
    let table = table.as_ref().map(bytes);
    let table = match table {
        Some(size) => Some(size?),
        None => None,
    };
    let parts = parts.iter().map(bytes).sum::<Option<u64>>()?;
    Some((parts + table.unwrap_or(0), table))
}

/// The model with its table, chosen or found by its name.
pub fn open(config: &Config, options: MoeOptions) -> Result<Gguf> {
    if let Some(table) = chosen(config) {
        check(&config.model, table)?;
        return Gguf::open_with_ple(&config.model, options, Some(table.to_owned()));
    }
    Gguf::open_with_moe_options(&config.model, options).map_err(|problem| {
        let parts = model_files::parts(&config.model);
        let no_file = parts.len() > 1 && replaced(&parts).is_some_and(|at| !parts[at].exists());
        let no_table = parts.len() == 1 && Gguf::head(&config.model).is_ok_and(|file| !file.tensors.contains_key(TABLE));
        match uses_table(&config.model) == Some(true) && (no_file || no_table) {
            true => problem.context("Part of the model was not found. If its PLE table is in a separate file, choose it under \"PLE file\" in Settings, Model"),
            false => problem,
        }
    })
}

#[cfg(test)]
mod tests;
