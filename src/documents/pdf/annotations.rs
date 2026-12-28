//! What was typed into the fields of a form, and notes written on a page. They lie over the page, each with a
//! drawing of its own.

use hayro_syntax::object::{Array, Dict, Name, Rect, Stream};
use hayro_syntax::page::Page;

use super::matrix::Matrix;

const HIDDEN: i32 = 1 << 1;
const MOST: usize = 5_000;

/// The drawings and their places.
pub fn filled_in<'a>(page: &Page<'a>) -> Vec<(Stream<'a>, Matrix)> {
    let list = page.raw().get::<Array>("Annots");
    list.iter().flat_map(|list| list.iter::<Dict>()).take(MOST).filter_map(|one| drawing(&one)).collect()
}

fn drawing<'a>(one: &Dict<'a>) -> Option<(Stream<'a>, Matrix)> {
    let kind = one.get::<Name>("Subtype")?;
    let hidden = one.get::<i32>("F").is_some_and(|flags| flags & HIDDEN != 0);
    if hidden || ![b"Widget".as_slice(), b"FreeText"].contains(&&*kind) {
        return None;
    }
    let looks = one.get::<Dict>("AP")?;
    // Boxes to tick have one for each state.
    let stream = looks.get::<Stream>("N").or_else(|| looks.get::<Dict>("N")?.get::<Stream>(one.get::<Name>("AS")?))?;
    let place = one.get::<Rect>("Rect")?;
    let inside = stream.dict().get::<Rect>("BBox")?;
    let (x, y) = matrix_of(stream.dict()).place((inside.x0, inside.y0));
    Some((stream, Matrix::moved(place.x0 - x, place.y0 - y)))
}

pub fn matrix_of(drawing: &Dict) -> Matrix {
    drawing.get::<[f64; 6]>("Matrix").map_or(Matrix::SAME, Matrix)
}

/// Text outside of the drawing is UTF-16, UTF-8 with a mark, or nearly Latin-1.
pub fn text_from(bytes: &[u8]) -> String {
    match bytes {
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes.iter().map(|&byte| char::from(byte)).collect(),
    }
}
