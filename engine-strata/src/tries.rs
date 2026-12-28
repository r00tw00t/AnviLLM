//! The ways to load a model on the graphics card, best first. When one doesn't fit, the next one takes less.
//!
//! First the sizes of `room.rs`, the last of them RustingStrata's own choice with its usual reserve. How much
//! the rest of a model needs is only known where somebody measured it (`measured.rs`), so that choice can be too
//! large. Then it chooses again and leaves more of the card free each time. A room that the user set gets only
//! the steps of `room.rs`: it is their number.

use anyhow::Result;

use crate::room::{is_full, sizes};
use crate::Config;

const NAME: &str = "STRATA_EXPERT_MB";
/// The usual reserve, this many times. From 512 MiB: 1, 2 and 4 GiB.
const MORE: [usize; 3] = [2, 4, 8];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Try {
    /// For the experts, in MiB. `None`: RustingStrata decides.
    pub room: Option<usize>,
    /// Stays free in MiB, when RustingStrata decides.
    pub free_mib: usize,
    /// RustingStrata also refuses whatever would take from that reserve later. Not with a larger reserve,
    /// which is there to be used.
    pub careful: bool,
}

pub struct Tries {
    all: Vec<Try>,
    at: usize,
    by_hand: bool,
}

impl Tries {
    /// `experts`: whether the model has some, because nothing else can make room here. `rest`: what it needs
    /// besides them, if that was measured. `card_mib`: what is free of the card.
    pub fn new(config: &Config, experts: bool, rest: Option<usize>, card_mib: Option<usize>) -> Self {
        let usual = config.free_vram_mib;
        let mut all: Vec<Try> = sizes(config.expert_mib, rest, card_mib)
            .into_iter()
            .map(|room| Try { room, free_mib: usual, careful: room.is_none() })
            .collect();
        let by_hand = config.expert_mib.is_some();
        if experts && !by_hand {
            all.extend(MORE.map(|times| Try { room: None, free_mib: usual * times, careful: false }));
        }
        Self { all, at: 0, by_hand }
    }

    pub fn first(&self) -> Try {
        self.all[0]
    }

    pub fn now(&self) -> Try {
        self.all[self.at]
    }

    /// How many were needed so far.
    pub fn count(&self) -> usize {
        self.at + 1
    }

    /// Goes on to the next one. `false`: it is another problem, or nothing is left to try.
    fn next(&mut self, problem: &anyhow::Error) -> bool {
        let goes_on = self.at + 1 < self.all.len() && is_full(problem);
        self.at += usize::from(goes_on);
        goes_on
    }

    /// The same for a model that was loaded and found the card full at its first text.
    pub fn next_after_loading(&mut self, problem: &anyhow::Error) -> bool {
        !self.by_hand && self.next(problem)
    }

    /// Calls `load` until it fits, from where the last call ended.
    pub fn load<T>(&mut self, mut load: impl FnMut(Try) -> Result<T>) -> Result<T> {
        loop {
            let now = self.now();
            match now.room {
                Some(room) => std::env::set_var(NAME, room.to_string()),
                None => std::env::remove_var(NAME),
            }
            match load(now) {
                Err(problem) if self.next(&problem) => {}
                result => return result,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of the measured model, and what is free of the card it was measured on.
    const MEASURED: (Option<usize>, Option<usize>) = (Some(3526), Some(5966));

    fn tries(by_hand: Option<usize>, experts: bool, (rest, card): (Option<usize>, Option<usize>)) -> Tries {
        Tries::new(&Config { expert_mib: by_hand, ..Config::default() }, experts, rest, card)
    }

    fn sized(room: usize) -> Try {
        Try { room: Some(room), free_mib: 512, careful: false }
    }

    const USUAL: Try = Try { room: None, free_mib: 512, careful: true };

    fn leaves(free_mib: usize) -> Try {
        Try { room: None, free_mib, careful: false }
    }

    fn full() -> anyhow::Error {
        anyhow::anyhow!("CUDA_ERROR_OUT_OF_MEMORY").context("the model did not fit on the GPU")
    }

    #[test]
    fn what_was_tried_before_comes_first_and_unchanged() {
        let more = [leaves(1024), leaves(2048), leaves(4096)];
        let own = [&[sized(2376), sized(2120), sized(1864), USUAL], &more[..]].concat();
        assert_eq!(tries(None, true, MEASURED).all, own);
        // 12 GB with 10.7 free, and a model that nobody has measured.
        assert_eq!(tries(None, true, (None, Some(10_957))).all, [&[USUAL], &more[..]].concat());
    }

    #[test]
    fn a_room_set_by_hand_and_a_model_without_experts_get_nothing_new() {
        let mut by_hand = tries(Some(1626), true, MEASURED);
        assert_eq!(by_hand.all, [sized(1626), sized(1370), sized(1114), USUAL]);
        assert!(!by_hand.next_after_loading(&full()) && by_hand.now() == sized(1626));
        assert_eq!(tries(None, false, (None, Some(5966))).all, [USUAL]);
    }

    /// One test for all that loads, because the room goes through the environment.
    #[test]
    fn takes_less_until_it_fits() {
        let mut seen = Vec::new();
        let mut it = tries(None, true, MEASURED);
        it.load(|now| {
            seen.push(std::env::var(NAME).ok());
            anyhow::ensure!(now.free_mib > 512, full());
            Ok(())
        })
        .unwrap();
        let size = |size: &str| Some(size.to_owned());
        assert_eq!(seen, [size("2376"), size("2120"), size("1864"), None, None]);
        assert_eq!((it.first(), it.now(), it.count()), (sized(2376), leaves(1024), 5));

        // The first text finds the card full: it goes on from there, and not from the beginning.
        assert!(it.next_after_loading(&full()));
        it.load(|now| Ok(assert_eq!(now, leaves(2048)))).unwrap();
        assert!(!it.next_after_loading(&anyhow::anyhow!("the file is broken")));
        assert!(it.next_after_loading(&full()));
        assert!(!it.next_after_loading(&full()), "nothing is left");

        let mut times = 0;
        let mut fail = |problem: fn() -> anyhow::Error| {
            times = 0;
            let _ = tries(None, true, MEASURED).load(|_| -> Result<()> {
                times += 1;
                Err(problem())
            });
            times
        };
        assert_eq!(fail(|| anyhow::anyhow!("the file is broken")), 1);
        assert_eq!(fail(full), 7);

        let mut it = tries(None, true, MEASURED);
        it.load(|_| Ok(())).unwrap();
        assert_eq!((it.now(), it.count()), (sized(2376), 1));
    }
}
