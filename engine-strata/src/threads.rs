//! How many processor threads a model gets. Rayon builds its shared pool once in a process, so a
//! model that is loaded again with another number runs in a pool of its own, as in RustingStrata's
//! own server.

use anyhow::Result;

/// As in RustingStrata's server.
const STACK: usize = 8 << 20;

/// Calls `work` so that everything it does with rayon has this many threads.
pub fn with<T: Send>(count: usize, work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    // Only the first call in a process counts.
    let _ = rayon::ThreadPoolBuilder::new().num_threads(count).build_global();
    if rayon::current_num_threads() == count {
        return work();
    }
    let name = |at| format!("model-{at}");
    rayon::ThreadPoolBuilder::new().num_threads(count).thread_name(name).stack_size(STACK).build()?.install(work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_is_loaded_again_gets_the_new_number() {
        for count in [2, 3, 1, 2] {
            let seen = with(count, || Ok((rayon::current_num_threads(), rayon::broadcast(|_| ()).len()))).unwrap();
            assert_eq!(seen, (count, count));
        }
    }

    #[test]
    fn a_problem_comes_back() {
        assert_eq!(with(4, || -> Result<()> { anyhow::bail!("no") }).unwrap_err().to_string(), "no");
    }
}
