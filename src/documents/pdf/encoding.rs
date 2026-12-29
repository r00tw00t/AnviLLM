//! Which letters the 256 codes of a simple font show, when the font doesn't say it in its own list.

use hayro_syntax::object::{Array, Dict, Name, Object};

use super::names::letter;
use crate::encoding::windows_letter;

pub type Letters = Vec<Option<String>>;

/// From 0x80 on, in the encoding of old Macs.
const MAC: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
/// Adobe's own, where it isn't ASCII.
const STANDARD: &str = "'’ `‘ ¡¡ ¢¢ ££ ¤⁄ ¥¥ ¦ƒ §§ ¨¤ ©' ª“ «« ¬‹ \u{AD}› ®ﬁ ¯ﬂ ±– ²† ³‡ ´· ¶¶ ·• ¸‚ ¹„ º” »» ¼… ½‰ ¿¿ Á` Â´ Ãˆ Ä˜ Å¯ Æ˘ Ç˙ È¨ Ê˚ Ë¸ Í˝ Î˛ Ïˇ Ð— áÆ ãª èŁ éØ êŒ ëº ñæ õı øł ùø úœ ûß";

fn windows(code: u8) -> Option<char> {
    Some(windows_letter(code)).filter(|letter| !letter.is_control())
}

fn mac(code: u8) -> Option<char> {
    match code {
        0x20..=0x7E => Some(code.into()),
        0x80.. => MAC.chars().nth(usize::from(code) - 0x80),
        _ => None,
    }
}

fn standard(code: u8) -> Option<char> {
    let mut pairs = STANDARD.split(' ').filter_map(|pair| {
        let mut letters = pair.chars();
        Some((letters.next()?, letters.next()?))
    });
    let other = pairs.find(|(from, _)| *from == char::from(code)).map(|(_, to)| to);
    other.or_else(|| (0x20..=0x7E).contains(&code).then(|| code.into()))
}

/// Fonts with symbols have an order of their own. Nearly always it is the dot of a list that is wanted.
fn symbols(font: &str) -> bool {
    ["Wingdings", "Webdings", "Dingbats"].iter().any(|name| font.contains(name))
}

const SYMBOL_LATIN: &str = " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼";
const SYMBOL_MORE: &str = "€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…│─↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊⟨®©™∑";
const SYMBOL_TOP: &str = "\u{F8EB}\u{F8EC}\u{F8ED}\u{F8EE}\u{F8EF}\u{F8F0}\u{F8F1}\u{F8F2}\u{F8F3}\u{F8F4}\u{FFFD}\u{232A}\u{222B}\u{2320}\u{F8F5}\u{2321}\u{F8F6}\u{F8F7}\u{F8F8}\u{F8F9}\u{F8FA}\u{F8FB}\u{F8FC}\u{F8FD}\u{F8FE}";

fn symbol(code: u8) -> Option<char> {
    match code {
        0x20..=0x7E => SYMBOL_LATIN.chars().nth(usize::from(code) - 0x20),
        0xA0..=0xE5 => SYMBOL_MORE.chars().nth(usize::from(code) - 0xA0),
        0xE6..=0xFE => SYMBOL_TOP.chars().nth(usize::from(code) - 0xE6).filter(|letter| *letter != '\u{FFFD}'),
        _ => None,
    }
}

pub fn letters(font: &Dict, name: &str) -> Letters {
    let more = font.get::<Dict>("Encoding");
    let base = more.as_ref().map_or_else(|| font.get::<Name>("Encoding"), |more| more.get::<Name>("BaseEncoding"));
    let true_type = font.get::<Name>("Subtype").is_some_and(|kind| &*kind == b"TrueType");
    let table: fn(u8) -> Option<char> = match base.as_deref() {
        Some(b"WinAnsiEncoding") => windows,
        Some(b"MacRomanEncoding") => mac,
        _ if name.contains("Symbol") => symbol,
        _ if symbols(name) => |code| (code > 0x20).then_some('•'),
        _ if true_type => windows,
        _ => standard,
    };
    let mut letters: Letters = (0..=255).map(|code| table(code).map(String::from)).collect();
    let differences = more.and_then(|more| more.get::<Array>("Differences"));
    let mut code = 0_usize;
    for entry in differences.iter().flat_map(|list| list.iter::<Object>()) {
        match entry {
            Object::Number(number) => code = usize::try_from(number.as_i64()).unwrap_or(usize::MAX),
            Object::Name(name) => {
                if let Some(place) = letters.get_mut(code) {
                    // Some programs only number their glyphs. The code itself is the best guess then.
                    *place = letter(name.as_str()).or_else(|| windows(code as u8).filter(|_| code > 0x20 && *name != *b".notdef").map(String::from));
                }
                code = code.saturating_add(1);
            }
            _ => {}
        }
    }
    letters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_whole() {
        assert_eq!(MAC.chars().count(), 128);
        assert_eq!((mac(0x8C), mac(0xFF), mac(0x41)), (Some('å'), Some('ˇ'), Some('A')));
        assert_eq!((standard(0x27), standard(0xD0), standard(0xFB), standard(0xE4)), (Some('’'), Some('—'), Some('ß'), None));
        assert_eq!((windows(0x80), windows(0xE5), windows(0x81)), (Some('€'), Some('å'), None));
        let named = ["adieresis", "f_i", "A.swash", "uni20AC", "g123", ".notdef", "ffi"].map(letter);
        assert_eq!(named, ["ä", "fi", "A", "€", "", "", "ﬃ"].map(|text| Some(text.to_owned()).filter(|text| !text.is_empty())));
        assert_eq!((SYMBOL_LATIN.chars().count(), SYMBOL_MORE.chars().count(), SYMBOL_TOP.chars().count()), (95, 70, 25));
        assert_eq!((symbol(0x20), symbol(0x61), symbol(0x62)), (Some(' '), Some('α'), Some('β')));
        assert_eq!((symbol(0xE5), symbol(0xF2), symbol(0xF0)), (Some('∑'), Some('∫'), None));
    }
}
