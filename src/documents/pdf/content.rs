//! Follows the drawing of a page and hands on every letter with its place.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use hayro_syntax::content::ops::TypedInstruction as Do;
use hayro_syntax::content::TypedIter;
use hayro_syntax::object::{Array, Dict, Name, Number, Object, ObjectIdentifier, Stream};
use hayro_syntax::page::{Page, Resources};

use super::annotations;
use super::font::{Font, UNKNOWN};
use super::lines::{Lines, Piece};
use super::matrix::{length, Matrix, Point};
use crate::documents::MOST_TEXT;

/// Drawings can hold drawings.
const DEEPEST: usize = 8;
/// The clock is asked once for so many steps.
const STEPS: usize = 256;
/// Saved states of a page. A broken one only ever saves.
const MOST_SAVED: usize = 512;
/// All content streams of a page together, before any of it is read.
const MOST_CONTENT: usize = MOST_TEXT * 4;

#[derive(Clone)]
struct State {
    matrix: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    letter_gap: f64,
    word_gap: f64,
    scale: f64,
    leading: f64,
    rise: f64,
}

/// Text that the file gives for a group of letters, because they say something else, such as one that is torn
/// apart at the end of a line.
struct Instead {
    text: Option<String>,
    /// Groups inside it that are still open.
    open: usize,
    /// Its piece is in the text already.
    pushed: bool,
}

pub struct Reader {
    fonts: HashMap<ObjectIdentifier, Rc<Font>>,
    lines: Lines,
    until: Instant,
    steps: usize,
    taken: usize,
    instead: Option<Instead>,
    /// The last letters and where they began. Some files print twice for bold letters.
    twice: (String, Point),
    pub stopped: bool,
    /// Something was left out by a bound, not by the clock.
    pub cut: bool,
    /// All letters, and those that nobody can name.
    pub letters: usize,
    pub unknown: usize,
}

impl Reader {
    pub fn new(until: Instant) -> Self {
        Self {
            fonts: HashMap::new(), lines: Lines::default(), until, steps: 0, taken: 0, instead: None, twice: Default::default(),
            stopped: false, cut: false, letters: 0, unknown: 0,
        }
    }

    pub fn page(&mut self, page: &Page) -> String {
        self.instead = None;
        self.twice = Default::default();
        // Not through the page, which would keep every page unpacked.
        if let Some(stream) = page.raw().get::<Stream>("Contents") {
            self.stream(&stream, page.resources());
        } else if let Some(streams) = page.raw().get::<Array>("Contents") {
            let mut whole = Vec::new();
            for part in streams.iter::<Stream>() {
                if self.is_over() {
                    break;
                }
                let data = part.decoded_data().unwrap_or_default();
                let room = MOST_CONTENT.saturating_sub(whole.len());
                if data.len() > room {
                    whole.extend_from_slice(&data[..room]);
                    self.cut = true;
                    break;
                }
                whole.extend_from_slice(&data);
                whole.push(b' ');
            }
            self.draw(&whole, page.resources(), Matrix::SAME, 0, None);
        }
        for (stream, matrix) in annotations::filled_in(page) {
            self.instead = None;
            self.twice = Default::default();
            self.form(&stream, page.resources(), matrix, 1, None);
        }
        std::mem::take(&mut self.lines).end()
    }

    fn stream(&mut self, stream: &Stream, resources: &Resources) {
        if let Ok(data) = stream.decoded_data() {
            self.draw(&data, resources, Matrix::SAME, 0, None);
        }
    }

    /// A drawing inside another one.
    fn form(&mut self, stream: &Stream, around: &Resources, matrix: Matrix, depth: usize, from: Option<&State>) {
        if depth > DEEPEST {
            self.cut = true;
            return;
        }
        let Ok(data) = stream.decoded_data() else { return };
        let own = stream.dict().get::<Dict>("Resources").map(Resources::new);
        let matrix = annotations::matrix_of(stream.dict()).then(matrix);
        self.draw(&data, own.as_ref().unwrap_or(around), matrix, depth, from);
    }

    fn font(&mut self, resources: &Resources, name: &Name) -> Option<Rc<Font>> {
        let id = resources.fonts.get_ref(name).map(ObjectIdentifier::from);
        if let Some(known) = id.and_then(|id| self.fonts.get(&id)) {
            return Some(known.clone());
        }
        let font = Rc::new(Font::new(&resources.get_font(name)?));
        self.fonts.extend(id.map(|id| (id, font.clone())));
        Some(font)
    }

    fn is_over(&mut self) -> bool {
        self.steps += 1;
        self.stopped = self.stopped || self.taken > MOST_TEXT || (self.steps.is_multiple_of(STEPS) && Instant::now() > self.until);
        self.stopped
    }

    fn draw(&mut self, data: &[u8], resources: &Resources, matrix: Matrix, depth: usize, from: Option<&State>) {
        let mut now = from.cloned().unwrap_or(State {
            matrix, font: None, size: 0.0, letter_gap: 0.0, word_gap: 0.0, scale: 1.0, leading: 0.0, rise: 0.0,
        });
        now.matrix = matrix;
        let mut saved = Vec::new();
        // The start of the line, and the place of the next letter.
        let (mut line, mut at) = (Matrix::SAME, Matrix::SAME);
        let mut steps = TypedIter::new(data);
        while let Some(step) = steps.next() {
            if self.is_over() {
                return;
            }
            let mut down = |x: f64, y: f64| {
                line = Matrix::moved(x, y).then(line);
                line
            };
            match step {
                Do::SaveState(_) if saved.len() < MOST_SAVED => saved.push(now.clone()),
                Do::RestoreState(_) => now = saved.pop().unwrap_or(now),
                Do::Transform(m) => now.matrix = matrix_from([m.0, m.1, m.2, m.3, m.4, m.5]).then(now.matrix),
                Do::BeginText(_) => (line, at) = (Matrix::SAME, Matrix::SAME),
                Do::SetTextMatrix(m) => {
                    line = matrix_from([m.0, m.1, m.2, m.3, m.4, m.5]);
                    at = line;
                }
                Do::NextLine(step) => at = down(step.0.as_f64(), step.1.as_f64()),
                Do::NextLineAndSetLeading(step) => {
                    now.leading = -step.1.as_f64();
                    at = down(step.0.as_f64(), step.1.as_f64());
                }
                Do::NextLineUsingLeading(_) => at = down(0.0, -now.leading),
                Do::TextFont(font) => {
                    now.size = font.1.as_f64();
                    now.font = self.font(resources, font.0);
                }
                Do::CharacterSpacing(gap) => now.letter_gap = gap.0.as_f64(),
                Do::WordSpacing(gap) => now.word_gap = gap.0.as_f64(),
                Do::HorizontalScaling(scale) => now.scale = scale.0.as_f64() / 100.0,
                Do::TextLeading(leading) => now.leading = leading.0.as_f64(),
                Do::TextRise(rise) => now.rise = rise.0.as_f64(),
                Do::ShowText(text) => self.show(&now, &mut at, text.0.as_bytes()),
                Do::NextLineAndShowText(text) => {
                    at = down(0.0, -now.leading);
                    self.show(&now, &mut at, text.0.as_bytes());
                }
                Do::ShowTextWithParameters(text) => {
                    (now.word_gap, now.letter_gap) = (text.0.as_f64(), text.1.as_f64());
                    at = down(0.0, -now.leading);
                    self.show(&now, &mut at, text.2.as_bytes());
                }
                Do::ShowTexts(texts) => {
                    for part in texts.0.iter::<Object>() {
                        match part {
                            Object::String(text) => self.show(&now, &mut at, text.as_bytes()),
                            Object::Number(back) => at = now.forward(-back.as_f64() / 1000.0 * now.size, now.scale).then(at),
                            _ => {}
                        }
                    }
                }
                Do::XObject(name) => {
                    let drawing = resources.get_x_object(name.0);
                    let is_form = |stream: &Stream| stream.dict().get::<Name>("Subtype").is_some_and(|kind| &*kind == b"Form");
                    if let Some(drawing) = drawing.filter(is_form) {
                        self.form(&drawing, resources, now.matrix, depth + 1, Some(&now));
                    }
                }
                Do::BeginMarkedContent(_) => self.group(None),
                Do::BeginMarkedContentWithProperties(group) => {
                    let about = match group.1 {
                        Object::Dict(about) => Some(about.clone()),
                        Object::Name(name) => resources.properties.get::<Dict>(name),
                        _ => None,
                    };
                    let text = about.and_then(|about| about.get::<hayro_syntax::object::String>("ActualText"));
                    self.group(text.map(|text| annotations::text_from(text.as_bytes())));
                }
                Do::EndMarkedContent(_) => {
                    if let Some(instead) = &mut self.instead {
                        instead.open -= 1;
                        if instead.open == 0 {
                            self.instead = None;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn group(&mut self, text: Option<String>) {
        match &mut self.instead {
            Some(instead) => instead.open += 1,
            None => self.instead = text.map(|text| Instead { text: Some(text), open: 1, pushed: false }),
        }
    }

    fn show(&mut self, now: &State, at: &mut Matrix, bytes: &[u8]) {
        let Some(font) = now.font.clone() else { return };
        let glyphs = font.glyphs(bytes);
        let whole = Matrix([now.size * now.scale, 0.0, 0.0, now.size, 0.0, now.rise]);
        let first = whole.then(*at).then(now.matrix);
        let begin = first.place((0.0, 0.0));
        let size = length(first.step((0.0, 1.0)));
        let text: String = glyphs.iter().map(|glyph| glyph.text.as_str()).collect();
        let step = (begin.0 - self.twice.1.0, begin.1 - self.twice.1.1);
        let again = !text.trim().is_empty() && self.twice.0 == text && length(step) < size * 0.12;
        self.twice = (text, begin);
        let direction = first.step(if font.down { (0.0, -1.0) } else { (1.0, 0.0) });
        let long = length(direction);
        // Letters without any size, or a place that no page has.
        let visible = long.is_finite() && long > 0.0 && size > 0.0 && begin.0.is_finite() && begin.1.is_finite();
        for glyph in glyphs {
            let place = whole.then(*at).then(now.matrix);
            let gap = now.letter_gap + if glyph.space { now.word_gap } else { 0.0 };
            // From top to bottom each letter takes its whole height.
            let width = if font.down { 1.0 } else { glyph.width };
            *at = now.forward(width * now.size + gap, now.scale).then(*at);
            if again || !visible {
                continue;
            }
            let end = place.place(if font.down { (0.0, -1.0) } else { (width, 0.0) });
            let (text, extend) = match &mut self.instead {
                Some(instead) if instead.pushed => (String::new(), true),
                Some(instead) => (instead.text.take().unwrap_or_default(), false),
                None => (glyph.text, false),
            };
            if text.is_empty() {
                if extend {
                    self.lines.extend_end(end);
                }
                continue;
            }
            if let Some(instead) = &mut self.instead {
                instead.pushed = true;
            }
            self.taken += text.len();
            if !text.trim().is_empty() {
                self.letters += 1;
                self.unknown += usize::from(text == UNKNOWN);
            }
            let along = (direction.0 / long, direction.1 / long);
            self.lines.push(&Piece { text: &text, start: place.place((0.0, 0.0)), end, along, size });
        }
    }
}

impl State {
    fn forward(&self, step: f64, scale: f64) -> Matrix {
        match self.font.as_ref().is_some_and(|font| font.down) {
            true => Matrix::moved(0.0, -step),
            false => Matrix::moved(step * scale, 0.0),
        }
    }
}

fn matrix_from(numbers: [Number; 6]) -> Matrix {
    Matrix(numbers.map(|number| number.as_f64()))
}
