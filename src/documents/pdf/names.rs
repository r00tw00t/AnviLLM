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
    let parts: Option<Vec<String>> = name
        .split('_')
        .map(|part| {
            let mut letters = part.chars();
            match (letters.next(), letters.next()) {
                (Some(letter), None) => Some(letter.to_string()),
                _ => known.get(part).map(|letter| letter.to_string()).or_else(|| coded(part)),
            }
        })
        .collect();
    parts.map(|parts| parts.concat())
}

/// `uni00E4`, `uni006600690061` or `u1F600`.
fn coded(name: &str) -> Option<String> {
    if let Some(code) = name.strip_prefix("uni") {
        let fits = !code.is_empty() && code.len().is_multiple_of(4) && code.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !fits {
            return None;
        }
        return code.as_bytes().chunks(4).map(|part| from_hex(std::str::from_utf8(part).ok()?)).collect();
    }
    let code = name.strip_prefix('u').filter(|code| (4..=6).contains(&code.len()))?;
    from_hex(code).map(String::from)
}

fn from_hex(code: &str) -> Option<char> {
    u32::from_str_radix(code, 16).ok().and_then(char::from_u32)
}
