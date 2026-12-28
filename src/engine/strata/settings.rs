//! What the engine gets from the user's settings (`src/options/`).

use anvillm_engine_strata::{Config, RunOn, ECO};

use crate::options::Options;

pub struct Settings(Options);

impl Settings {
    /// The flags, and the file beside the program.
    pub fn beside_program() -> Result<Self, String> {
        let options = Options::read()?;
        match options.get("model") {
            Some(_) => Ok(Self(options)),
            None => Err("No model is chosen yet. Auto tune at the bottom left finds one for this computer and sets it up. Or choose a GGUF file yourself in Settings (Ctrl+,)".into()),
        }
    }

    pub fn name(&self) -> String {
        self.0.model_name().unwrap_or_default()
    }

    pub fn config(self) -> Config {
        let mut config = Config::default();
        for_loading(&self.0, &mut config);
        for_answers(&self.0, &mut config);
        config
    }
}

fn set<T>(place: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *place = value;
    }
}

fn for_loading(options: &Options, config: &mut Config) {
    let size = |name| options.whole(name).map(|value| value as usize);
    let cache = |name| match options.text(name) {
        Some("f16") => Some("f16".to_owned()),
        Some("q5_1") => Some("q5".to_owned()),
        Some("q4_0" | "iq4_nl") => Some("q4".to_owned()),
        Some(_) => Some("q8".to_owned()),
        None => None,
    };
    set(&mut config.model, options.path("model"));
    config.ple = options.path("ple");
    config.mmproj = options.path("mmproj");
    config.run_on = match options.text("run-on") {
        Some("card") => RunOn::Card,
        Some("processor") => RunOn::Processor,
        _ => RunOn::Automatic,
    };
    set(&mut config.pictures_on_card, options.switch("mmproj-offload"));
    config.picture_tokens = size("image-max-tokens").filter(|_| options.whole("image-max-tokens").is_some_and(|most| most > 0));
    set(&mut config.context, size("ctx-size"));
    config.expert_mib = options.whole("expert-room-mib").map(|value| value as usize);
    set(&mut config.cache_type_k, cache("cache-type-k"));
    set(&mut config.cache_type_v, cache("cache-type-v"));
    set(&mut config.threads, size("threads"));
    set(&mut config.drafts, size("spec-draft-n-max"));
    set(&mut config.copy_guesses, options.switch("copy-guesses"));
    if options.text("spec-type") == Some("none") {
        config.drafts = 0;
    }
}

/// These can change between two answers, so a value that is no longer set gets its default back.
pub fn for_answers(options: &Options, config: &mut Config) {
    let normal = Config::default();
    config.temperature = options.part("temp").unwrap_or(normal.temperature);
    config.top_p = options.part("top-p").unwrap_or(normal.top_p);
    config.top_k = options.whole("top-k").map_or(normal.top_k, |most| most as usize);
    config.repeat_penalty = options.part("repeat-penalty").unwrap_or(normal.repeat_penalty);
    config.repeat_last_n = options.whole("repeat-last-n").map_or(normal.repeat_last_n, |count| count as i32);
    config.max_tokens = options.whole("predict").map_or(normal.max_tokens, |most| most.max(0) as usize);
    config.rest = if options.text("power") == Some("eco") { ECO } else { normal.rest };
}

/// Whether these are the settings of the model that `config` was loaded with.
pub fn are_for(options: &Options, config: &Config) -> bool {
    options.path("model").is_none_or(|model| model == config.model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::GROUPS;
    use serde_json::json;

    fn config(options: Options) -> Config {
        Settings(options).config()
    }

    #[test]
    fn nothing_set_means_the_engines_own_settings() {
        assert_eq!(format!("{:?}", config(Options::default())), format!("{:?}", Config::default()));
    }

    /// The defaults that the user is shown are those of the engine.
    #[test]
    fn the_defaults_are_the_same_here_and_there() {
        let mut all = Options::default();
        for setting in GROUPS.iter().flat_map(|group| group.settings).filter(|setting| !setting.default.is_empty()) {
            all.set(setting.name, setting.read(setting.default).unwrap());
        }
        assert_eq!(format!("{:?}", config(all.clone())), format!("{:?}", Config::default()));
        let given = config(all);
        assert_eq!((given.temperature, given.top_p, given.top_k), (0.6, 0.95, 40));
        assert_eq!((given.repeat_penalty, given.repeat_last_n), (1.05, 64));
        assert_eq!((given.cache_type_k.as_str(), given.cache_type_v.as_str()), ("q8", "q8"));
        assert_eq!((given.threads, given.drafts, given.expert_mib), (6, 1, None));
    }

    /// No setting that this engine uses is forgotten here.
    #[test]
    fn every_setting_reaches_the_engine() {
        let other = |name| match name {
            "model" | "ple" | "mmproj" => "other.gguf",
            "mmproj-offload" | "preheat" => "false",
            "copy-guesses" => "false",
            "cache-type-k" | "cache-type-v" => "f16",
            "load-mode" => "mlock",
            "lazy-mode" | "flash-attn" => "off",
            "spec-type" => "none",
            "run-on" => "processor",
            "power" => "eco",
            "image-max-tokens" | "ctx-size" | "predict" => "5000",
            "temp" | "top-p" | "spec-draft-p-min" => "0.5",
            "repeat-penalty" => "1.5",
            "expert-room-mib" => "2394",
            _ => "7",
        };
        let normal = format!("{:?}", Config::default());
        for setting in GROUPS.iter().flat_map(|group| group.settings)
            .filter(|setting| setting.name != "alias" && crate::options::here::visible_here(setting)) {
            let mut options = Options::default();
            options.set(setting.name, setting.read(other(setting.name)).unwrap());
            assert_ne!(format!("{:?}", config(options)), normal, "{}", setting.name);
        }
    }

    #[test]
    fn answer_settings_are_read_again_and_go_back_to_the_default() {
        let mut options = Options::default();
        options.set("predict", json!(10));
        options.set("temp", json!(0.2));
        options.set("top-k", json!(7));
        options.set("power", json!("eco"));
        let mut config = Config::default();
        for_answers(&options, &mut config);
        assert_eq!((config.max_tokens, config.temperature, config.top_k, config.rest), (10, 0.2, 7, ECO));
        let mut options = Options::default();
        options.set("predict", json!(25));
        for_answers(&options, &mut config);
        assert_eq!((config.max_tokens, config.temperature, config.top_k, config.rest), (25, 0.6, 40, 0));
    }

    #[test]
    fn a_model_that_is_only_chosen_changes_nothing_yet() {
        let mut options = Options::default();
        options.set("model", json!("a.gguf"));
        let loaded = config(options);
        let mut options = Options::default();
        assert!(are_for(&options, &loaded));
        options.set("model", json!("a.gguf"));
        assert!(are_for(&options, &loaded));
        options.set("model", json!("b.gguf"));
        assert!(!are_for(&options, &loaded));
    }
}
