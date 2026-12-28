//! The line "PLE file" in the settings: whether the chosen model has a PLE table at all, and whether the
//! chosen file fits. Both are read from the beginning of the files, so it is known before loading.

use crate::options::Options;

/// In place of what the line says otherwise.
pub const OFF: &str = "This model has no PLE table, so it doesn't need a file here.";

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Look {
    /// The model has no use for the file.
    pub off: bool,
    pub problem: Option<String>,
}

#[cfg(not(feature = "strata"))]
pub fn look(_options: &Options, _loading: bool) -> Look {
    Look::default()
}

/// `loading`: a model is being loaded. Its loader counts the open files, so none is opened then.
#[cfg(feature = "strata")]
pub fn look(options: &Options, loading: bool) -> Look {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    type File = (PathBuf, Option<(u64, SystemTime)>);
    // The page is brought up to date with every click, and the files hardly ever change.
    thread_local!(static LAST: RefCell<Option<([Option<File>; 2], Look)>> = const { RefCell::new(None) });

    let state = |file: &Path| std::fs::metadata(file).ok().and_then(|about| Some((about.len(), about.modified().ok()?)));
    let files = ["model", "ple"].map(|name| options.path(name).map(|file| (file.clone(), state(&file))));
    let known = LAST.with_borrow(|last| last.as_ref().filter(|(of, _)| *of == files).map(|(_, look)| look.clone()));
    if let Some(look) = known {
        return look;
    }
    if loading {
        return Look::default();
    }
    let look = read(options.path("model").as_deref(), options.path("ple").as_deref());
    LAST.set(Some((files, look.clone())));
    look
}

#[cfg(feature = "strata")]
fn read(model: Option<&std::path::Path>, ple: Option<&std::path::Path>) -> Look {
    use anvillm_engine_strata::table_file;

    // Without a model, or with one that can't be read, the line stays as it is. A file that is gone is told by the page.
    let Some((model, uses)) = model.and_then(|model| Some((model, table_file::uses_table(model)?))) else {
        return Look::default();
    };
    if !uses {
        return Look { off: true, problem: None };
    }
    let wrong = ple.filter(|file| file.is_file()).and_then(|file| table_file::check(model, file).err());
    Look { off: false, problem: wrong.map(|problem| format!("{problem:#}.")) }
}

#[cfg(all(test, feature = "strata"))]
mod tests {
    use super::*;

    /// A GGUF file without tensors, with one number if it has a name.
    fn file(name: &str, number: Option<&str>) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("anvillm-ple-line-{}-{name}", std::process::id()));
        let text = |text: &str| [&(text.len() as u64).to_le_bytes(), text.as_bytes()].concat();
        let mut out = b"GGUF\x03\0\0\0".to_vec();
        out.extend(0_u64.to_le_bytes());
        out.extend((1 + u64::from(number.is_some())).to_le_bytes());
        out.extend([text("general.architecture"), 8_u32.to_le_bytes().to_vec(), text("made-up")].concat());
        if let Some(name) = number {
            out.extend([text(name), 4_u32.to_le_bytes().to_vec(), 1_u32.to_le_bytes().to_vec()].concat());
        }
        out.resize(out.len().next_multiple_of(32), 0);
        std::fs::write(&path, out).unwrap();
        path
    }

    #[test]
    fn the_line_knows_the_model_and_the_file() {
        let with = file("with.gguf", Some("made-up.ple.heads_per_ngram"));
        let without = file("without.gguf", None);
        let mut options = Options::default();
        assert_eq!(look(&options, false), Look::default(), "no model yet");
        let mut choose = |name, file: &std::path::Path| {
            options.set(name, file.to_string_lossy().into());
            look(&options, false)
        };
        assert_eq!(choose("model", &with), Look::default());
        let wrong = choose("ple", &without);
        assert!(!wrong.off && wrong.problem.unwrap().contains("no PLE table in"));
        assert_eq!(choose("model", &without), Look { off: true, problem: None });
        assert_eq!(choose("model", std::path::Path::new("gone.gguf")), Look::default());
        for file in [with, without] {
            std::fs::remove_file(file).unwrap();
        }
    }
}
