//! The files that a model lies in.

use std::path::{Path, PathBuf};

/// The file itself, or all parts of a model named `-00001-of-0000N.gguf`.
pub fn parts(first: &Path) -> Vec<PathBuf> {
    let split = || {
        let (start, total) = first.file_name()?.to_str()?.strip_suffix(".gguf")?.rsplit_once("-of-")?;
        let (name, part) = start.rsplit_once('-')?;
        let number = |text: &str| text.parse::<usize>().ok().filter(|_| text.len() == 5);
        let (part, count) = (number(part)?, number(total)?);
        if !(1..=count).contains(&part) {
            return None;
        }
        Some((1..=count).map(|part| first.with_file_name(format!("{name}-{part:05}-of-{total}.gguf"))).collect())
    };
    split().unwrap_or_else(|| vec![first.to_owned()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_all_parts_of_a_model() {
        let names = ["m/x-Q4-00001-of-00002.gguf", "m/x-Q4-00002-of-00002.gguf"].map(PathBuf::from);
        assert_eq!(parts(&names[0]), names);
        assert_eq!(parts(&names[1]), names);
    }

    #[test]
    fn a_name_that_only_looks_like_a_part_is_one_file() {
        for name in ["out-of-ideas", "x-Q4-of-00001", "x-00001-of-00000", "x-00000-of-00002", "x-00003-of-00002"] {
            let file = PathBuf::from(format!("m/{name}.gguf"));
            assert_eq!(parts(&file), [file]);
        }
    }
}
