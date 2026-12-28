//! How wide the letters of a font are, in parts of its size. Without that nobody knows where a word ends.

use std::collections::HashMap;

use hayro_syntax::object::{Array, Dict, Object};

/// Of Helvetica, from the space to `~`. The 14 fonts that every reader has may come without widths, and Times
/// is near enough.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278,
    584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667,
    944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333,
    500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
/// A file can name a range of any size.
const MOST: usize = 70_000;

pub struct Widths {
    known: HashMap<u32, f64>,
    other: f64,
}

impl Widths {
    pub fn of(&self, code: u32) -> f64 {
        self.known.get(&code).copied().unwrap_or(self.other)
    }

    /// `scale` is 0.001, except in fonts that are drawn by the file itself.
    pub fn simple(font: &Dict, name: &str, scale: f64) -> Self {
        let first = font.get::<u32>("FirstChar").unwrap_or(0);
        let listed = font.get::<Array>("Widths");
        let known: HashMap<u32, f64> = listed.iter().flat_map(|list| list.iter::<f64>()).take(256).zip(first..).map(|(width, code)| (code, width * scale)).collect();
        if !known.is_empty() {
            let missing = font.get::<Dict>("FontDescriptor").and_then(|about| about.get::<f64>("MissingWidth"));
            return Self { known, other: missing.unwrap_or(0.0) * scale };
        }
        if name.contains("Courier") {
            return Self { known, other: 0.6 };
        }
        Self { known: (32..).zip(HELVETICA).map(|(code, width)| (code, f64::from(width) / 1000.0)).collect(), other: 0.55 }
    }

    /// Of a font with more than 256 letters: `first [widths]` or `first last width`, over and over.
    pub fn wide(font: &Dict) -> Self {
        let mut known = HashMap::new();
        let list = font.get::<Array>("W");
        let mut entries = list.iter().flat_map(|list| list.iter::<Object>());
        while let (Some(first), Some(second)) = (entries.next().and_then(whole), entries.next()) {
            match second {
                Object::Array(widths) => known.extend((first..).zip(widths.iter::<f64>().map(|width| width / 1000.0)).take(MOST)),
                second => {
                    let (Some(last), Some(width)) = (whole(second), entries.next().and_then(Object::into_f32)) else { break };
                    known.extend((first..=last).take(MOST).map(|code| (code, f64::from(width) / 1000.0)));
                }
            }
            if known.len() > MOST {
                break;
            }
        }
        Self { known, other: font.get::<f64>("DW").unwrap_or(1000.0) / 1000.0 }
    }
}

fn whole(object: Object) -> Option<u32> {
    u32::try_from(object.into_number()?.as_i64()).ok()
}
