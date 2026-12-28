//! Finds and unpacks single parts of a ZIP file in memory. What it says about itself is not trusted: unpacking
//! stops at a limit, whatever size it names.

use std::io::Read;

use flate2::read::DeflateDecoder;

const END: &[u8] = b"PK\x05\x06";
const ENTRY: &[u8] = b"PK\x01\x02";
const FILE: &[u8] = b"PK\x03\x04";
const END_SIZE: usize = 22;
/// Unpacked, all parts together. A book of 1,000 pages has about 20 MB of XML.
const MOST: usize = 128 * 1024 * 1024;
const MOST_ENTRIES: usize = 20_000;

struct Entry<'a> {
    name: &'a [u8],
    method: u16,
    packed: usize,
    at: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry<'a>>,
    left: usize,
}

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        // A comment of at most 64 KB can follow the end.
        let last = bytes.len().checked_sub(END_SIZE)?;
        let first = last.saturating_sub(usize::from(u16::MAX));
        let end = (first..=last).rev().find(|&at| bytes[at..].starts_with(END))?;
        let mut at = four(bytes, end + 16)?;
        let mut entries = Vec::new();
        for _ in 0..usize::from(two(bytes, end + 10)?).min(MOST_ENTRIES) {
            if !bytes.get(at..)?.starts_with(ENTRY) {
                return None;
            }
            let length = usize::from(two(bytes, at + 28)?);
            let name = bytes.get(at + 46..at + 46 + length)?;
            entries.push(Entry { name, method: two(bytes, at + 10)?, packed: four(bytes, at + 20)?, at: four(bytes, at + 42)? });
            at += 46 + length + usize::from(two(bytes, at + 30)?) + usize::from(two(bytes, at + 32)?);
        }
        Some(Self { bytes, entries, left: MOST })
    }

    /// `None` when the part is not there, damaged or too large.
    pub fn text(&mut self, name: &str) -> Option<String> {
        let name = name.trim_start_matches('/').as_bytes();
        let entry = self.entries.iter().find(|entry| entry.name.eq_ignore_ascii_case(name))?;
        let head = self.bytes.get(entry.at..)?;
        if !head.starts_with(FILE) {
            return None;
        }
        let start = 30 + usize::from(two(head, 26)?) + usize::from(two(head, 28)?);
        let packed = head.get(start..start.checked_add(entry.packed)?)?;
        let mut unpacked = Vec::new();
        let most = self.left as u64 + 1;
        match entry.method {
            0 => packed.take(most).read_to_end(&mut unpacked).ok()?,
            8 => DeflateDecoder::new(packed).take(most).read_to_end(&mut unpacked).ok()?,
            _ => return None,
        };
        self.left = self.left.checked_sub(unpacked.len())?;
        crate::encoding::decode(unpacked)
    }
}

fn two(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn four(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)).ok()
}
