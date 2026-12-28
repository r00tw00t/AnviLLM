//! Which settings are tried, and which of them win.
//!
//! Only two really differ between computers and leave the answers as good as they are: the
//! processor's threads, and how many tokens the model guesses ahead. The room for experts on the
//! graphics card is the engine's own business, and nothing here may ask for more of it.

use crate::from_strata::cores::thread_candidates;
use crate::speeds::Speeds;

/// Two runs with the same settings differ by up to about 3 %.
const CLEARLY: f64 = 1.03;
/// A card that is too full shows as a slow prefill, without any error.
const AS_GOOD: f64 = 0.97;
/// Pairs of runs, old and new taking turns, before anything is changed.
const PAIRS: usize = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub threads: usize,
    /// Tokens guessed ahead, 0 for none.
    pub guesses: usize,
}

/// What the user has not set by hand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Free {
    pub threads: bool,
    pub guesses: bool,
}

#[derive(PartialEq, Debug)]
pub struct Outcome {
    pub choice: Choice,
    pub before: Speeds,
    /// The same as `before` when nothing was clearly faster.
    pub after: Speeds,
}

pub enum Problem {
    Stopped,
    /// These settings don't work here. Fine for one that is only tried.
    Failed(String),
}

pub type Measured = Result<Speeds, Problem>;

/// How many threads are tried: half of the real cores up to all of them, and every thread that the
/// processor has. Those are the best on some with two threads for each core.
pub fn thread_counts(cores: Option<usize>, logical: usize) -> Vec<usize> {
    let mut counts = thread_candidates(cores.unwrap_or(logical));
    if logical >= 2 && !counts.contains(&logical) {
        counts.push(logical);
    }
    counts
}

/// `counts` are those of `thread_counts`.
fn others(now: Choice, free: Free, counts: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let mut threads = if free.threads { counts.to_vec() } else { Vec::new() };
    threads.retain(|&count| count != now.threads);
    let guesses = [0, 1, 2].into_iter().filter(|&count| free.guesses && count != now.guesses).collect();
    (threads, guesses)
}

/// At most so many measurements.
pub fn length(now: Choice, free: Free, counts: &[usize]) -> usize {
    let (threads, guesses) = others(now, free, counts);
    2 + threads.len() + guesses.len() + 2 * PAIRS
}

fn faster(new: Speeds, old: Speeds) -> bool {
    new.decode >= old.decode * CLEARLY && new.prefill >= old.prefill * AS_GOOD
}

/// `measure` is told what is tried and why.
pub fn search(now: Choice, free: Free, counts: &[usize], measure: &mut dyn FnMut(Choice, &str) -> Measured) -> Result<Outcome, Problem> {
    // The first one reads the model from the disk, so it doesn't count.
    measure(now, "Warming up")?;
    let first = measure(now, "Your current settings")?;
    let (mut best, mut speed) = (now, first);
    let (threads, guesses) = others(now, free, counts);

    let mut attempt = |choice: Choice, about: &str, best: &mut Choice, speed: &mut Speeds| -> Result<(), Problem> {
        match measure(choice, about) {
            // Always against the settings of now, so that small losses of prefill can't add up.
            Ok(new) if faster(new, first) && new.decode > speed.decode => (*best, *speed) = (choice, new),
            Ok(_) | Err(Problem::Failed(_)) => {}
            Err(stopped) => return Err(stopped),
        }
        Ok(())
    };
    for count in threads {
        attempt(Choice { threads: count, ..best }, &format!("{count} CPU threads"), &mut best, &mut speed)?;
    }
    for count in guesses {
        let about = match count {
            0 => "Without speculative decoding".to_owned(),
            1 => "Speculative decoding, 1 token".to_owned(),
            count => format!("Speculative decoding, {count} tokens"),
        };
        attempt(Choice { guesses: count, ..best }, &about, &mut best, &mut speed)?;
    }
    if best == now {
        return Ok(Outcome { choice: now, before: first, after: first });
    }

    // The best of several is often only the luckiest, so it has to win once more.
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for _ in 0..PAIRS {
        old.push(measure(now, "Testing the old settings again")?);
        new.push(measure(best, "Testing the best settings again")?);
    }
    let (before, after) = (Speeds::middle(&old), Speeds::middle(&new));
    Ok(match faster(after, before) {
        true => Outcome { choice: best, before, after },
        false => Outcome { choice: now, before, after: before },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Choice = Choice { threads: 6, guesses: 1 };
    const ALL: Free = Free { threads: true, guesses: true };

    fn run(free: Free, speed: impl FnMut(Choice) -> Measured) -> (Result<Outcome, Problem>, Vec<Choice>) {
        run_with(&thread_counts(Some(12), 12), free, speed)
    }

    fn run_with(counts: &[usize], free: Free, mut speed: impl FnMut(Choice) -> Measured) -> (Result<Outcome, Problem>, Vec<Choice>) {
        let mut tried = Vec::new();
        let outcome = search(NOW, free, counts, &mut |choice, _| {
            tried.push(choice);
            speed(choice)
        });
        (outcome, tried)
    }

    fn ok(decode: f64, prefill: f64) -> Measured {
        Ok(Speeds { decode, prefill })
    }

    #[test]
    fn takes_what_is_clearly_faster() {
        let (outcome, tried) = run(ALL, |choice| ok(30.0 + choice.threads as f64 - 5.0 * choice.guesses.abs_diff(1) as f64, 300.0));
        assert_eq!(outcome.ok().unwrap().choice, Choice { threads: 12, guesses: 1 });
        assert_eq!(tried.len(), length(NOW, ALL, &thread_counts(Some(12), 12)));
    }

    #[test]
    fn a_full_card_never_wins() {
        let (outcome, _) = run(ALL, |choice| if choice.guesses == 2 { ok(60.0, 50.0) } else { ok(30.0, 300.0) });
        assert_eq!(outcome.ok().unwrap().choice, NOW);
    }

    #[test]
    fn small_differences_and_lucky_runs_change_nothing() {
        let (outcome, tried) = run(ALL, |choice| ok(30.0 + 0.1 * choice.threads as f64, 300.0));
        assert_eq!(outcome.ok().unwrap().choice, NOW);
        assert_eq!(tried.len(), 8, "nothing to check again");
        let mut lucky = 0;
        let (outcome, _) = run(ALL, |choice| {
            lucky += usize::from(choice.threads == 12);
            ok(if choice.threads == 12 && lucky == 1 { 40.0 } else { 30.0 }, 300.0)
        });
        assert_eq!(outcome.ok().unwrap().choice, NOW);
    }

    #[test]
    fn leaves_alone_what_was_set_by_hand() {
        let (_, tried) = run(Free { threads: false, guesses: true }, |_| ok(30.0, 300.0));
        assert!(tried.iter().all(|choice| choice.threads == 6));
        let (_, tried) = run(Free { threads: true, guesses: false }, |_| ok(30.0, 300.0));
        assert!(tried.iter().all(|choice| choice.guesses == 1));
    }

    #[test]
    fn settings_that_fail_are_skipped_but_a_stop_stops() {
        let (outcome, _) = run(ALL, |choice| if choice == NOW { ok(30.0, 300.0) } else { Err(Problem::Failed("no".into())) });
        assert_eq!(outcome.ok().unwrap().choice, NOW);
        let (outcome, tried) = run(ALL, |choice| if choice == NOW { ok(30.0, 300.0) } else { Err(Problem::Stopped) });
        assert!(matches!(outcome, Err(Problem::Stopped)) && tried.len() == 3);
    }

    /// A Ryzen 7 7435H, 8 cores with 16 threads, wrote 7 % faster with all 16 than with 6.
    #[test]
    fn tries_every_thread_of_the_processor_too() {
        assert_eq!(thread_counts(Some(8), 16), [4, 6, 7, 8, 16]);
        assert_eq!(thread_counts(Some(6), 6), [3, 4, 5, 6], "none twice");
        assert_eq!(thread_counts(Some(2), 4), [4]);
        assert_eq!(thread_counts(None, 12), thread_counts(Some(12), 12), "without the number of cores");
        let (outcome, tried) = run_with(&thread_counts(Some(8), 16), ALL, |choice| ok(if choice.threads == 16 { 43.1 } else { 40.3 }, 525.0));
        assert_eq!(outcome.ok().unwrap().choice, Choice { threads: 16, guesses: 1 });
        assert_eq!(tried.len(), 12);
    }
}
