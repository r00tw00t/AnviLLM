//! Which models run on this computer.

use super::card;
use super::models::Model;
use crate::computer::Computer;

/// Below this, answers are shorter and simpler than what AnviLLM was made for.
const SMALL: u64 = 10_000_000_000;

/// The best one that fits, and then a smaller one for those who don't want to load that much.
pub fn suggest<'a>(models: &'a [Model], computer: &Computer) -> Result<Vec<&'a Model>, String> {
    if let (Some(card), None) = (&computer.card, computer.card_gb) {
        return Err(format!("The size of the GPU's memory could not be read ({card}). Restart the computer and try again."));
    }
    let ram = computer.ram_gb.unwrap_or(0);
    let fits = |model: &&Model| model.fits.iter().any(|&(least_ram, least_card)| ram >= least_ram && usable_gb(computer) >= least_card);
    let found: Vec<_> = models.iter().rev().filter(fits).take(2).collect();
    if found.is_empty() {
        let least_ram = models.iter().flat_map(|model| &model.fits).map(|&(ram, _)| ram).min().unwrap_or(0);
        return Err(format!("The smallest model needs {least_ram} GB of RAM. This computer has {ram} GB, so none would run well."));
    }
    Ok(found)
}

/// The memory of a card that the engine runs on. 0: the processor does everything.
fn usable_gb(computer: &Computer) -> u64 {
    computer.card_gb.filter(|_| card::works(computer.card_level)).unwrap_or(0)
}

/// What to expect when the best one is a small one, and what the computer lacks for more.
pub fn note(best: &Model, computer: &Computer) -> String {
    if best.bytes() > SMALL {
        return String::new();
    }
    let runs = match &computer.card {
        _ if usable_gb(computer) > 0 => "This is a small model. It fits this computer, but makes more mistakes than a large one.".to_owned(),
        Some(card) => format!("{card} is too old for AnviLLM, so a small model runs on the CPU. Answers are slower and simpler."),
        None if cfg!(target_os = "linux") => "No NVIDIA GPU was found, so a small model runs on the CPU. Answers are slower and simpler. If you have one, install the NVIDIA driver for your system (on Debian also the package libcuda1), restart the computer and open Auto tune again."
            .to_owned(),
        None => "No NVIDIA GPU was found, so a small model runs on the CPU. Answers are slower and simpler. If you have one, install its latest driver from nvidia.com and open Auto tune again."
            .to_owned(),
    };
    format!("{runs} Qwen4 35B-A3B needs 16 GB of RAM and a GeForce GTX 10 or newer with 6 GB.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::models::List;

    fn on(ram: u64, card: u64) -> Vec<String> {
        let computer = Computer { card: Some("Card".into()), card_gb: Some(card), ram_gb: Some(ram), ..Computer::default() };
        let list = List::built_in();
        suggest(&list.models, &computer).map_or(Vec::new(), |found| found.iter().map(|model| model.version.clone()).collect())
    }

    #[test]
    fn suggests_the_best_one_that_fits() {
        assert_eq!(on(16, 6), ["GSQ-RCO IQ3_XXS", "IQ4_XS"]);
        assert_eq!(on(16, 8), ["GSQ-RCO Q3_K", "GSQ-RCO IQ3_XXS"]);
        assert_eq!(on(16, 12)[0], "GSQ-RCO Q4_K_S");
        assert_eq!(on(16, 24)[0], "UD-Q4_K_XL");
        assert_eq!(on(32, 6)[0], "UD-Q4_K_XL");
        assert_eq!(on(32, 12)[0], "UD-Q5_K_M");
        assert_eq!(on(64, 8)[0], "UD-Q6_K_XL");
    }

    #[test]
    fn weak_computers_get_a_small_one() {
        assert_eq!(on(8, 8), ["IQ4_XS", "Q4_K_M"]);
        assert_eq!(on(16, 4), ["IQ4_XS", "Q4_K_M"]);
        assert_eq!(on(8, 2), ["Q4_K_M"]);
        assert!(on(4, 4).is_empty());
    }

    #[test]
    fn says_what_the_computer_lacks() {
        let list = List::built_in();
        let best = |computer: &Computer| {
            let best = suggest(&list.models, computer)?[0];
            Ok::<_, String>((best.name.clone(), note(best, computer)))
        };
        let (name, note) = best(&Computer { ram_gb: Some(64), ..Computer::default() }).unwrap();
        assert!(name == "Qwen3.5 2B" && note.starts_with("No NVIDIA GPU"));
        let old = Computer { card: Some("GeForce GTX 980 Ti".into()), card_gb: Some(6), card_level: Some((5, 2)), ram_gb: Some(16), ..Computer::default() };
        let (name, note) = best(&old).unwrap();
        assert!(name == "Qwen3.5 2B" && note.starts_with("GeForce GTX 980 Ti is too old"));
        let card = |ram, gb| Computer { card: Some("Card".into()), card_gb: gb, ram_gb: Some(ram), ..Computer::default() };
        assert!(best(&card(8, Some(4))).unwrap().1.starts_with("This is a small model"));
        assert_eq!(best(&card(16, Some(6))).unwrap().1, "");
        assert!(best(&card(4, Some(4))).unwrap_err().contains("needs 8 GB of RAM"));
        assert!(best(&card(16, None)).unwrap_err().contains("could not be read"));
    }
}
