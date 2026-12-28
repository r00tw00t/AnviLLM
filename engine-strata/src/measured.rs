//! What a model needs on the graphics card besides its experts, where somebody has measured it.
//!
//! It can't be told from the file alone, and a number that is too small makes everything 5 to 10 times
//! slower. So only a model that is in [`ALL`] gets the largest room for its experts.
//! To add one: load it with a fixed `expert-room-mib`, read a long text, look at a picture, and take the
//! highest "dedicated" memory of the program minus the room.

use crate::{table_file, Config};

struct Measured {
    /// All parts of the file together. Another file of the same model has other weights.
    bytes: u64,
    /// Those of its PLE table. The card never holds it, so another file with the table changes nothing here.
    table: u64,
    /// It holds up to this context and chunk, with this type of K/V.
    context: usize,
    chunk: usize,
    cache_type: &'static str,
    /// Weights, state, K/V, prefill and working room, in MiB.
    rest: usize,
}

const ALL: &[Measured] = &[
    // Qwen4 35B-A3B Heretic v3 GSQ-RCO IQ3_XXS: at most 5913 MiB on the card, 2387 of them experts.
    Measured { bytes: 27_058_172_384, table: 11_520_258_240, context: 32_768, chunk: 2_048, cache_type: "q8", rest: 3_526 },
];

/// In MiB. `None`: nobody has measured this model with these settings.
pub fn rest(config: &Config) -> Option<usize> {
    let (bytes, table) = table_file::sizes(config)?;
    find(config, bytes, table)
}

/// `table`: the bytes of a table that was chosen on its own, which are part of `bytes`.
fn find(config: &Config, bytes: u64, table: Option<u64>) -> Option<usize> {
    let fits = |one: &&Measured| {
        let same = match table {
            Some(table) => one.bytes - one.table == bytes - table,
            None => one.bytes == bytes,
        };
        same
            && config.context <= one.context
            && config.chunk <= one.chunk
            && config.cache_type_k == one.cache_type
            && config.cache_type_v == one.cache_type
    };
    ALL.iter().find(fits).map(|one| one.rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_for_the_measured_model_and_settings() {
        // The two parts of the file as they lie on the laptop.
        let bytes = 15_537_914_144 + 11_520_258_240;
        let config = Config::default();
        assert_eq!(find(&config, bytes, None), Some(3_526));
        assert_eq!(find(&Config { context: 16_384, ..config.clone() }, bytes, None), Some(3_526));
        assert_eq!(find(&config, bytes + 1, None), None);
        assert_eq!(find(&Config { chunk: 4_096, ..config.clone() }, bytes, None), None);
        assert_eq!(find(&Config { context: 65_536, ..config.clone() }, bytes, None), None);
        assert_eq!(find(&Config { cache_type_k: "q5".to_owned(), ..config.clone() }, bytes, None), None);
        // With its table from another file, of another size.
        assert_eq!(find(&config, 15_537_914_144 + 21_760_423_792, Some(21_760_423_792)), Some(3_526));
        assert_eq!(find(&config, 15_537_914_145 + 11_520_258_240, Some(11_520_258_240)), None);
        assert_eq!(rest(&config), None, "without a file");
    }
}
