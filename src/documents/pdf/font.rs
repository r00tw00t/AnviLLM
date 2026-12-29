//! A font of a PDF: which letters its codes mean, and how wide they are. The shapes don't matter here.

use hayro_cmap::{BfString, CMap, WritingMode};
use hayro_syntax::object::{Array, Dict, Name, Stream};

use super::encoding::{self, Letters};
use super::widths::Widths;

/// What stands for a letter that nobody can name.
pub const UNKNOWN: &str = "\u{FFFD}";

enum Codes {
    /// One byte for each letter.
    Simple(Letters),
    /// Two bytes, or as its list says. The numbers mean nothing by themselves.
    Wide(Option<Box<CMap>>),
    /// Two bytes that are the letter itself.
    Unicode,
}

pub struct Font {
    codes: Codes,
    /// The font's own list of what its codes mean.
    to_letters: Option<Box<CMap>>,
    widths: Widths,
    /// Written from top to bottom.
    pub down: bool,
}

pub struct Glyph {
    /// Empty for one that shows nothing.
    pub text: String,
    pub width: f64,
    /// A space of one byte, which can be made wider.
    pub space: bool,
}

fn map(font: &Dict, key: &str) -> Option<Box<CMap>> {
    let stream = font.get::<Stream>(key)?;
    CMap::parse(&stream.decoded_data().ok()?, |_| None).map(Box::new)
}

impl Font {
    pub fn new(font: &Dict) -> Self {
        let name = font.get::<Name>("BaseFont").map(|name| name.as_str().to_owned()).unwrap_or_default();
        let to_letters = map(font, "ToUnicode");
        let kind = font.get::<Name>("Subtype");
        if kind.as_deref() != Some(b"Type0") {
            // Fonts that are drawn by the file itself have a scale of their own.
            let own = font.get::<Array>("FontMatrix").and_then(|matrix| matrix.iter::<f64>().next());
            let scale = own.filter(|_| kind.as_deref() == Some(b"Type3")).unwrap_or(0.001);
            let widths = Widths::simple(font, &name, scale);
            return Self { codes: Codes::Simple(encoding::letters(font, &name)), to_letters, widths, down: false };
        }
        let inner = font.get::<Array>("DescendantFonts").and_then(|fonts| fonts.iter::<Dict>().next()).unwrap_or_default();
        let named = font.get::<Name>("Encoding").map(|name| name.as_str().to_owned()).unwrap_or_default();
        let encoded = map(font, "Encoding");
        let codes = match named.starts_with("Uni") && (named.contains("UCS2") || named.contains("UTF16")) {
            true => Codes::Unicode,
            false => Codes::Wide(encoded),
        };
        let down = match named.is_empty() {
            true => matches!(&codes, Codes::Wide(Some(list)) if list.metadata().writing_mode == Some(WritingMode::Vertical)),
            false => named.ends_with("-V"),
        };
        Self { codes, to_letters, widths: Widths::wide(&inner), down }
    }

    /// The first letter of these bytes, and how many it takes.
    fn code(&self, bytes: &[u8]) -> (u32, usize) {
        let number = |count: usize| bytes[..count].iter().fold(0, |number, &byte| number << 8 | u32::from(byte));
        let two = bytes.len().min(2);
        match &self.codes {
            Codes::Simple(_) => (number(1), 1),
            Codes::Unicode if bytes.len() >= 4 => {
                let high = u16::from_be_bytes([bytes[0], bytes[1]]);
                let low = u16::from_be_bytes([bytes[2], bytes[3]]);
                match (0xD800..=0xDBFF).contains(&high) && (0xDC00..=0xDFFF).contains(&low) {
                    true => (number(4), 4),
                    false => (number(two), two),
                }
            }
            Codes::Wide(Some(list)) => {
                let fits = |count: &usize| {
                    let code = number(*count);
                    list.codespace_ranges().iter().any(|range| usize::from(range.byte_len()) == *count && (range.low()..=range.high()).contains(&code))
                };
                let count = (1..=bytes.len().min(4)).find(fits).unwrap_or(two);
                (number(count), count)
            }
            _ => (number(two), two),
        }
    }

    pub fn glyphs(&self, mut bytes: &[u8]) -> Vec<Glyph> {
        let mut glyphs = Vec::new();
        while !bytes.is_empty() {
            let (code, count) = self.code(bytes);
            let inner = match &self.codes {
                Codes::Wide(Some(list)) => list.lookup_cid_code(code, count as u8).unwrap_or(code),
                _ => code,
            };
            glyphs.push(Glyph { text: self.letter(code), width: self.widths.of(inner), space: count == 1 && code == 32 });
            bytes = &bytes[count..];
        }
        glyphs
    }

    fn letter(&self, code: u32) -> String {
        let listed = self
            .to_letters
            .as_ref()
            .and_then(|list| {
                list.lookup_bf_string(code).or_else(|| match &self.codes {
                    Codes::Unicode => unicode_char(code).and_then(|letter| list.lookup_bf_string(letter as u32)),
                    _ => None,
                })
            })
            .map(|text| match text {
                BfString::Char(letter) => letter.to_string(),
                BfString::String(text) => text,
            });
        let listed = listed.filter(|text| !text.contains(['\0', '\u{FFFD}']));
        let known = listed.or_else(|| match &self.codes {
            Codes::Simple(letters) => letters.get(code as usize)?.clone(),
            Codes::Unicode => unicode_char(code).map(String::from),
            Codes::Wide(_) => None,
        });
        known.unwrap_or_else(|| UNKNOWN.to_owned())
    }
}

/// A scalar value, or the pair of UTF-16 surrogates packed into four bytes.
fn unicode_char(code: u32) -> Option<char> {
    if let Some(letter) = char::from_u32(code) {
        return Some(letter);
    }
    let high = (code >> 16) as u16;
    let low = (code & 0xFFFF) as u16;
    if !(0xD800..=0xDBFF).contains(&high) || !(0xDC00..=0xDFFF).contains(&low) {
        return None;
    }
    let scalar = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
    char::from_u32(scalar)
}
