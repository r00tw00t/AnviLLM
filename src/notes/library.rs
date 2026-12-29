//! The user's notes and earlier chats in pieces, and the pieces that fit a question (BM25).
//! Everything stays in memory on this computer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::documents::{self, outline::page_in, Kind, NEVER};

const MOST_BYTES: u64 = 4 * 1024 * 1024;
const MOST_FILES: usize = 5_000;
/// PDF and Word files take longer, a moment for each.
const MOST_DOCUMENTS: usize = 500;
const DEEPEST: usize = 8;
/// Pieces of about this many bytes, cut between lines.
const PIECE: usize = 1_000;
/// Results that share less than this part of the question's meaning don't help.
const LEAST_IN_COMMON: f64 = 0.25;

const ENDINGS: [&str; 25] = [
    "txt", "md", "markdown", "rst", "org", "log", "rs", "py", "js", "ts", "tsx", "jsx", "toml",
    "json", "csv", "html", "htm", "c", "h", "cpp", "hpp", "java", "go", "sh", "ps1",
];
/// Made by tools, and never a note.
const SKIPPED: [&str; 3] = ["target", "node_modules", "__pycache__"];

/// Words that say nothing about the subject, in English and Swedish.
const COMMON: &str = " hello hi hey thanks thank please ok okay yes no yeah nope cool great good bye the \
    and for are but not you all any can had her was one our out with this that from have what when \
    where which who how why will would there their they them then than into its an of to in on at is \
    as by be or we he she do did does it if so my me your about och att det som en ett är på för med \
    jag du den har inte om av till vad hur när var kan ska vi de han hon hej tack ja nej ";

/// Time and size of a file, to see when it changes.
type Stamp = (Option<SystemTime>, u64);

/// The piece where a word stands, and how often.
type Place = (usize, u32);

struct Piece {
    line: usize,
    text: String,
    /// How many words it has.
    length: usize,
}

struct Source {
    name: String,
    stamp: Stamp,
    pieces: Vec<Piece>,
    /// Of a PDF: the lines where its pages begin, and their numbers.
    pages: Vec<(usize, usize)>,
    /// The pieces that have a word, and how often. So a question looks up its words once for each
    /// file and not for each piece.
    words: HashMap<String, Vec<Place>>,
}

impl Source {
    /// Such as `ideas.md:12`, or `report.pdf, page 3`.
    fn place(&self, line: usize) -> String {
        match self.pages.iter().rev().find(|(start, _)| *start <= line) {
            Some((_, page)) => format!("{}, page {page}", self.name),
            None => format!("{}:{line}", self.name),
        }
    }
}

/// A piece of a note that fits the question.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub place: String,
    pub text: String,
}

/// A document that is new or changed, waiting to be read outside the lock.
pub struct Waiting {
    pub path: PathBuf,
    pub name: String,
    stamp: Stamp,
}

#[derive(Default)]
pub struct Library {
    sources: HashMap<PathBuf, Source>,
}

impl Library {
    /// Read the text files and chats, and give back the documents that are new or changed.
    pub fn awaiting(&mut self, notes: &Path, chats: &[PathBuf], chat: impl Fn(&Path) -> Option<(String, String)>) -> Vec<Waiting> {
        let mut files = Vec::new();
        list(notes, 0, &mut files);
        let known: HashSet<&PathBuf> = files.iter().chain(chats).collect();
        self.sources.retain(|path, _| known.contains(path));
        let (mut documents, mut waiting) = (0, Vec::new());
        for path in &files {
            let name = path.strip_prefix(notes).unwrap_or(path).to_string_lossy().replace('\\', "/");
            if is_document(path) {
                documents += 1;
                if documents > MOST_DOCUMENTS {
                    continue;
                }
                if !self.knows(path) {
                    waiting.extend(stamp(path).map(|stamp| Waiting { path: path.clone(), name, stamp }));
                }
                continue;
            }
            self.read(path, MOST_BYTES, || Some((name, crate::encoding::decode(std::fs::read(path).ok()?)?)));
        }
        for path in chats {
            self.read(path, MOST_BYTES, || chat(path).map(|(title, text)| (format!("Chat “{title}”"), text)));
        }
        waiting
    }

    /// Read what is new or changed. New PDF and Word files are only read when there is `time` for them. Gives how many are left.
    pub fn refresh(&mut self, notes: &Path, chats: &[PathBuf], time: bool, chat: impl Fn(&Path) -> Option<(String, String)>) -> usize {
        let waiting = self.awaiting(notes, chats, chat);
        if !time { return waiting.len(); }
        for Waiting { path, name, .. } in waiting {
            self.read(&path, u64::MAX, || Some((name, documents::read(&path, &NEVER).ok()?.text)));
        }
        0
    }

    /// Puts a document in, if it did not change while it was being read outside the lock.
    pub fn store_document(&mut self, waiting: Waiting, text: Option<String>) {
        if stamp(&waiting.path) != Some(waiting.stamp) { return; }
        self.put(&waiting.path, waiting.name, waiting.stamp, text.unwrap_or_default());
    }

    fn knows(&self, path: &Path) -> bool {
        stamp(path).is_none_or(|stamp| self.sources.get(path).is_some_and(|source| source.stamp == stamp))
    }

    fn read(&mut self, path: &Path, most: u64, text: impl FnOnce() -> Option<(String, String)>) {
        if self.knows(path) {
            return;
        }
        let Some(stamp) = stamp(path) else {
            return;
        };
        let (name, text) = match stamp.1 <= most {
            true => text().unwrap_or_default(),
            false => Default::default(),
        };
        self.put(path, name, stamp, text);
    }

    fn put(&mut self, path: &Path, name: String, stamp: Stamp, text: String) {
        let (pieces, words) = cut(&text, |line| is_document(path) && page_in(line).is_some());
        let starts = text.lines().enumerate().filter(|_| is_document(path));
        let pages = starts.filter_map(|(at, line)| Some((at + 1, page_in(line)?))).collect();
        self.sources.insert(path.to_owned(), Source { name, stamp, pieces, pages, words });
    }

    pub fn count(&self) -> usize {
        self.sources.values().filter(|source| !source.pieces.is_empty()).count()
    }

    /// The best pieces for a question, best first. `without` is the chat it is asked in.
    pub fn find(&self, question: &str, without: Option<&Path>, most: usize) -> Vec<Found> {
        let wanted: HashSet<String> = words(question).into_iter().collect();
        let wanted: Vec<String> = wanted.into_iter().collect();
        let sources = || self.sources.iter().filter(|(path, _)| Some(path.as_path()) != without).map(|(_, source)| source);
        let count = sources().map(|source| source.pieces.len()).sum::<usize>() as f64;
        let words = sources().flat_map(|source| &source.pieces).map(|piece| piece.length).sum::<usize>();
        let average = words as f64 / count.max(1.0);
        // For each source: the words of the question that it has, and where.
        type Having<'a> = (&'a Source, Vec<(usize, &'a [Place])>);
        let having: Vec<Having> = sources()
            .map(|source| {
                let places = wanted.iter().enumerate();
                (source, places.filter_map(|(word, text)| Some((word, source.words.get(text)?.as_slice()))).collect())
            })
            .collect();
        let mut with = vec![0; wanted.len()];
        for (word, places) in having.iter().flat_map(|(_, words)| words) {
            with[*word] += places.len();
        }
        // Rare words say more than those that are everywhere.
        let weight = |with: usize| ((count - with as f64 + 0.5) / (with as f64 + 0.5) + 1.0).ln();
        let weights: Vec<f64> = with.into_iter().map(weight).collect();
        let all: f64 = weights.iter().sum();
        let mut hits: Vec<(f64, &Source, &Piece)> = Vec::new();
        for (source, words) in having {
            // The score of each piece, and how much of the question it shares.
            let mut scores = vec![(0.0, 0.0); if words.is_empty() { 0 } else { source.pieces.len() }];
            for (word, places) in words {
                for &(at, times) in places {
                    let times = f64::from(times);
                    let long = 0.25 + 0.75 * source.pieces[at].length as f64 / average;
                    scores[at].0 += weights[word] * times * 2.2 / (times + 1.2 * long);
                    scores[at].1 += weights[word];
                }
            }
            let fits = scores.into_iter().zip(&source.pieces).filter(|((_, shared), _)| *shared > 0.0 && *shared >= all * LEAST_IN_COMMON);
            hits.extend(fits.map(|((score, _), piece)| (score, source, piece)));
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)).then(a.2.line.cmp(&b.2.line)));
        hits.truncate(most);
        let found = hits.into_iter().map(|(_, source, piece)| Found {
            place: source.place(piece.line),
            text: piece.text.clone(),
        });
        found.collect()
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let info = path.metadata().ok()?;
    Some((info.modified().ok(), info.len()))
}

fn is_document(path: &Path) -> bool {
    matches!(Kind::of(path), Some(Kind::Pdf | Kind::Word))
}

fn list(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Links are not followed, so the notes can't lead anywhere else.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if files.len() >= MOST_FILES || name.starts_with('.') || SKIPPED.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if kind.is_dir() && depth < DEEPEST {
            list(&path, depth + 1, files);
        } else if kind.is_file() && (ENDINGS.contains(&ending.as_str()) || is_document(&path)) {
            files.push(path);
        }
    }
}

/// Cut into pieces, at an empty line in the second half and before a boundary. Also gives the words.
fn cut(text: &str, break_at: impl Fn(&str) -> bool) -> (Vec<Piece>, HashMap<String, Vec<Place>>) {
    let lines: Vec<(usize, &str)> = text.lines().enumerate().flat_map(|(at, line)| parts(line).map(move |part| (at + 1, part))).collect();
    let mut pieces = Vec::new();
    let mut places: HashMap<String, Vec<Place>> = HashMap::new();
    let mut start = 0;
    while start < lines.len() {
        let mut end = start;
        let mut length = 0;
        while end < lines.len() && (end == start || length + lines[end].1.len() < PIECE) {
            if end > start && break_at(lines[end].1) { break; }
            length += lines[end].1.len() + 1;
            end += 1;
            if length > PIECE / 2 && lines.get(end).is_some_and(|(_, line)| line.trim().is_empty()) {
                break;
            }
        }
        let first = lines[start..end].iter().position(|(_, line)| !line.trim().is_empty());
        if let Some(first) = first {
            let lines = &lines[start + first..end];
            let text = lines.iter().map(|(_, line)| *line).collect::<Vec<_>>().join("\n");
            let all = words(&text);
            let length = all.len();
            for word in all {
                let places = places.entry(word).or_default();
                match places.last_mut().filter(|(piece, _)| *piece == pieces.len()) {
                    Some((_, times)) => *times += 1,
                    None => places.push((pieces.len(), 1)),
                }
            }
            pieces.push(Piece { line: lines[0].0, text: text.trim_end().to_owned(), length });
        }
        start = end;
    }
    (pieces, places)
}

/// A line that is longer than a piece, such as a paragraph or a whole file without line ends, in
/// several parts. They end after a space if there is one.
fn parts(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(line);
    std::iter::from_fn(move || {
        let text = rest?;
        if text.len() <= 2 * PIECE {
            return rest.take();
        }
        let most = (0..=PIECE).rev().find(|&at| text.is_char_boundary(at))?;
        let end = text[..most].rfind(' ').map_or(most, |at| at + 1);
        rest = Some(&text[end..]);
        Some(&text[..end])
    })
}

fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    let says_something = |word: &&str| word.chars().count() > 1 && !COMMON.contains(&format!(" {word} "));
    words.filter(says_something).map(str::to_owned).collect()
}
