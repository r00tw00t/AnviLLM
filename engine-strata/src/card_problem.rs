//! Why the graphics card can't be used at all, in plain words.

use rusting_strata::cuda::cannot_run::CannotRun;

use crate::{no_driver, Config};

/// `None` when it is something else.
pub fn card_problem(problem: &anyhow::Error, config: &Config) -> Option<String> {
    if let Some(help) = no_driver::problem(problem) {
        return Some(help);
    }
    let usual = Config::default();
    let usual_types = config.cache_type_k == usual.cache_type_k && config.cache_type_v == usual.cache_type_v;
    Some(match problem.downcast_ref::<CannotRun>()? {
        CannotRun::TooOld(_) => {
            "This GPU is too old for AnviLLM. It needs a GeForce GTX 10 series or newer.".to_owned()
        }
        CannotRun::NoKernels(_) if !usual_types => {
            "On this GPU, AnviLLM only supports a q8_0 KV cache. Choose q8_0 for \"KV cache type (keys)\" and \"KV cache type (values)\" in Settings, then reload the model."
                .to_owned()
        }
        CannotRun::NoKernels(_) => {
            "This copy of AnviLLM has no code for this GPU. Reinstalling it may help.".to_owned()
        }
        CannotRun::Refused => format!(
            "The GPU driver rejected AnviLLM's code. Install the latest driver from nvidia.com, then restart AnviLLM. ({problem:#})"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_helps() {
        let usual = Config::default();
        let other = Config { cache_type_v: "f16".to_owned(), ..Config::default() };
        let said = |why: CannotRun, config| {
            card_problem(&anyhow::Error::from(why).context("CUDA init").context("loading"), config).unwrap()
        };
        assert!(said(CannotRun::TooOld("sm_52".into()), &usual).contains("too old"));
        assert!(said(CannotRun::NoKernels("sm_61".into()), &other).contains("KV cache type (values)"));
        assert!(said(CannotRun::NoKernels("sm_70".into()), &usual).contains("no code"));
        let driver = card_problem(&anyhow::anyhow!("CUDA_ERROR_INVALID_IMAGE").context(CannotRun::Refused), &usual);
        assert!(driver.unwrap().contains("CUDA_ERROR_INVALID_IMAGE"));
        assert_eq!(card_problem(&anyhow::anyhow!("something else"), &usual), None);
    }
}
