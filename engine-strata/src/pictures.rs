//! Looks at pictures, and reads prompts that have some.
//!
//! What the model saw stays in its memory for as long as the chat goes on from there. So nothing
//! of a picture is kept in RAM but its size: when it has to be read again, it is looked at again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure, Context, Result};
use rusting_strata::vision::image::dimensions_from_bytes;
use rusting_strata::vision::{decode_bytes, encode_image, VisionProjector};

use crate::prompt::Prompt;
use crate::read::{run, Read};
use crate::runner::Runner;
use crate::Config;

/// A picture by its content, not its name.
pub type PictureId = u64;

/// What a picture is to the model, part by part.
pub type Rows = Vec<Vec<f32>>;

struct Known {
    path: PathBuf,
    /// Tokens across and down.
    grid: (usize, usize),
}

pub struct Pictures {
    file: Option<PathBuf>,
    on_card: bool,
    /// Loaded with the first picture, because it is a file of 0.9 GB.
    projector: Option<VisionProjector>,
    known: HashMap<PictureId, Known>,
    /// Numbers for each token of the model.
    width: Option<usize>,
    /// Told `true` when it starts to look at a picture, and `false` afterwards.
    tell: Box<dyn Fn(bool) + Send>,
}

/// Says that looking has ended, also after a problem.
struct Looking<'a>(&'a dyn Fn(bool));

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        (self.0)(false);
    }
}

fn look(tell: &dyn Fn(bool)) -> Looking<'_> {
    tell(true);
    Looking(tell)
}

fn id_of(bytes: &[u8]) -> PictureId {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The engine itself doesn't compare them, and the model would read numbers that mean nothing.
fn belongs(file: usize, model: Option<usize>) -> Result<()> {
    ensure!(
        model.is_none_or(|model| model == file),
        "the vision file belongs to another model. Choose the one for this model in the settings"
    );
    Ok(())
}

impl Pictures {
    pub fn new(config: &Config, tell: impl Fn(bool) + Send + 'static) -> Self {
        // RustingStrata reads it when it opens the file.
        match config.picture_tokens {
            Some(most) => std::env::set_var("STRATA_IMAGE_MAX_TOKENS", most.to_string()),
            None => std::env::remove_var("STRATA_IMAGE_MAX_TOKENS"),
        }
        Self {
            file: config.mmproj.clone().filter(|file| file.is_file()),
            on_card: config.pictures_on_card,
            projector: None,
            known: HashMap::new(),
            width: None,
            tell: Box::new(tell),
        }
    }

    /// Pictures of these sizes, without a file.
    #[cfg(test)]
    pub fn made_up(grids: &[(PictureId, (usize, usize))]) -> Self {
        let known = grids.iter().map(|&(id, grid)| (id, Known { path: PathBuf::new(), grid })).collect();
        Self { known, ..Self::new(&Config::default(), |_| {}) }
    }

    /// The file for pictures is compared with it when it is opened.
    pub fn for_model(&mut self, width: usize) {
        self.width = Some(width);
    }

    pub fn can_see(&self) -> bool {
        self.file.is_some()
    }

    /// Gets a picture file ready for `Turn::pictures`. The file must not change afterwards.
    pub fn add(&mut self, path: &Path) -> Result<PictureId> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(path).with_context(|| format!("can't open the image {name}"))?;
        let id = id_of(&bytes);
        if let Some(known) = self.known.get_mut(&id) {
            // The same picture again, and the older file may be gone.
            known.path = path.to_owned();
            return Ok(id);
        }
        let _looking = look(&self.tell);
        // Its size is enough here. The rest is only read when the model looks at it.
        let size = dimensions_from_bytes(&bytes).map_err(|_| anyhow!("{name} is not a readable image"))?;
        if self.projector.is_none() {
            let file = self.file.as_ref().context("no vision model")?;
            let projector = VisionProjector::open(file).context("the vision model did not load")?;
            belongs(projector.cfg().projection_dim, self.width)?;
            self.projector = Some(projector);
        }
        let projector = self.projector.as_ref().context("no vision model")?;
        let grid = projector.count_tokens(size.0, size.1)?;
        self.known.insert(id, Known { path: path.to_owned(), grid });
        Ok(id)
    }

    /// Tokens across and down.
    pub fn grid(&self, id: PictureId) -> Option<(usize, usize)> {
        self.known.get(&id).map(|known| known.grid)
    }

    pub fn tokens(&self, id: PictureId) -> usize {
        self.grid(id).map_or(0, |(across, down)| across * down)
    }

    /// It takes seconds and can't be interrupted.
    fn look_at(&self, runner: &mut dyn Runner, id: PictureId) -> Result<Rows> {
        let known = self.known.get(&id).context("unknown picture")?;
        let projector = self.projector.as_ref().context("no vision model")?;
        let _looking = look(&self.tell);
        let begin = std::time::Instant::now();
        let picture = decode_bytes(&std::fs::read(&known.path)?).context("an image could not be read")?;
        let see = || encode_image(projector, &picture);
        let (rows, across, down) = runner.look(projector, self.on_card, known.grid, &see)?;
        ensure!((across, down) == known.grid, "an image has changed");
        if std::env::var_os("ANVILLM_DEBUG_TIMING").is_some() {
            eprintln!("[picture] {across} x {down} tokens, looked {:.2} s", begin.elapsed().as_secs_f64());
        }
        Ok(rows)
    }

    /// Reads what is new of a prompt with pictures. `None` when it was stopped.
    pub fn read(
        &self,
        runner: &mut dyn Runner,
        prompt: &Prompt,
        stopped: &dyn Fn() -> bool,
        progress: &dyn Fn(usize, usize),
    ) -> Result<Option<Read>> {
        let shown = prompt.shown()?;
        let known = runner.known(prompt);
        let mut rows: Vec<Rows> = Vec::new();
        for (at, (span, &id)) in shown.layout.images.iter().zip(&shown.ids).enumerate() {
            if stopped() {
                return Ok(None);
            }
            // Of a picture that the model still knows no rows are asked for.
            let seen = if span.start + span.n_tokens() <= known {
                Rows::new()
            } else if let Some(same) = shown.ids[..at].iter().position(|&old| old == id).filter(|&same| !rows[same].is_empty()) {
                rows[same].clone()
            } else {
                self.look_at(runner, id)?
            };
            rows.push(seen);
        }
        run(prompt.tokens.len(), stopped, progress, |between| runner.read_pictures(prompt, &rows, between))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_for_pictures_has_to_fit_the_model() {
        assert!(belongs(2048, Some(2048)).is_ok() && belongs(2048, None).is_ok());
        assert!(belongs(2048, Some(4096)).unwrap_err().to_string().contains("another model"));
    }
}
