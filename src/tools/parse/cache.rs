use std::cell::RefCell;
use std::collections::HashMap;

use super::{read_call_now, Broken, Call};

type ReadResult = (Option<Result<Call, Broken>>, usize, bool);

thread_local! {
    static CACHE: RefCell<HashMap<(usize, usize, bool, bool), ReadResult>> = RefCell::new(HashMap::new());
}

pub(super) fn clear() {
    CACHE.with(|cache| cache.borrow_mut().clear());
}

pub fn read_call(body: &str, bare: bool, deep: bool) -> (Option<Result<Call, Broken>>, usize, bool) {
    let key = (body.as_ptr() as usize, body.len(), bare, deep);
    if let Some(found) = CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return found;
    }
    let made = read_call_now(body, bare, deep);
    CACHE.with(|cache| {
        cache.borrow_mut().insert(key, made.clone());
    });
    made
}
