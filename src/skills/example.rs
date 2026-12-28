//! The skill that comes with AnviLLM, as something useful and as a pattern for own ones. It is put
//! into the folder when that is made, and never again: a change or a deletion by the user stays.

use std::path::Path;

const NAME: &str = "three-js";
const FILES: [(&str, &str); 2] = [
    ("SKILL.md", include_str!("../../data/skills/three-js/SKILL.md")),
    ("references/post-processing.md", include_str!("../../data/skills/three-js/references/post-processing.md")),
];

/// Makes the folder for skills with the example in it. One that is there already is left alone.
pub fn put_into_new(folder: &Path) -> std::io::Result<()> {
    if folder.symlink_metadata().is_ok() {
        return Ok(());
    }
    for (name, text) in FILES {
        let file = folder.join(NAME).join(name);
        std::fs::create_dir_all(file.parent().unwrap_or(folder))?;
        std::fs::write(file, text)?;
    }
    Ok(())
}
