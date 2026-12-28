//! Which letter the name of a glyph means, such as `adieresis`.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Made by `tools/make_glyph_names.py`.
const NAMES: &str = include_str!("../../../data/glyph-names.txt");

pub fn letter(name: &str) -> Option<String> {
    static KNOWN: OnceLock<HashMap<&str, char>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        NAMES.lines().filter_map(|line| line.split_once(' ')).filter_map(|(name, code)| Some((name, from_hex(code)?))).collect()
    });
    // `f_i` is one glyph for two letters, and behind a dot stands only how it looks.
    let name = name.split('.').next().filter(|name| !name.is_empty())?;
    let one = |name: &str| {
        let mut letters = name.chars();
        match (letters.next(), letters.next()) {
            (Some(letter), None) => Some(letter),
            _ => known.get(name).copied().or_else(|| coded(name)),
        }
    };
    name.split('_').map(one).collect()
}

/// `uni00E4` or `u1F600`.
fn coded(name: &str) -> Option<char> {
    let code = name.strip_prefix("uni").filter(|code| code.len() == 4).or_else(|| name.strip_prefix('u').filter(|code| (4..=6).contains(&code.len())))?;
    from_hex(code)
}

fn from_hex(code: &str) -> Option<char> {
    u32::from_str_radix(code, 16).ok().and_then(char::from_u32)
}
