//! `read_skill`: instructions of the user for one kind of work. Its description holds the list of them,
//! so it is made anew when that changes. Where the list comes from is not known here.

use super::catalog::{self, Tool, READ_SKILL};

/// Now and the ones before, which stay in memory until the program ends, a few KB. The same list is
/// not made twice.
#[derive(Default)]
struct Made {
    all: Vec<&'static Tool>,
    offered: Option<&'static Tool>,
}

#[cfg(not(test))]
fn with<T>(work: impl FnOnce(&mut Made) -> T) -> T {
    use std::sync::{Mutex, PoisonError};
    static MADE: Mutex<Made> = Mutex::new(Made { all: Vec::new(), offered: None });
    work(&mut MADE.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tests run side by side, and most of them count the tools.
#[cfg(test)]
fn with<T>(work: impl FnOnce(&mut Made) -> T) -> T {
    thread_local!(static MADE: std::cell::RefCell<Made> = std::cell::RefCell::default());
    MADE.with_borrow_mut(work)
}

/// `list` has a line for each skill. Without any there is no tool.
pub fn offer(list: &str) {
    let plain = catalog::find(READ_SKILL).filter(|_| !list.is_empty());
    with(|made| made.offered = plain.map(|plain| made.with_list(plain, list)));
}

impl Made {
    fn with_list(&mut self, plain: &'static Tool, list: &str) -> &'static Tool {
        let description = format!("{}{list}", plain.description);
        if let Some(same) = self.all.iter().find(|tool| tool.description == description) {
            return same;
        }
        let tool: &'static Tool = Box::leak(Box::new(Tool { description: String::leak(description), ..*plain }));
        self.all.push(tool);
        tool
    }
}

pub fn offered() -> Option<&'static Tool> {
    with(|made| made.offered)
}

/// What the model reads about it before every chat, with the JSON around it.
pub fn letters() -> usize {
    const AROUND: usize = 420;
    offered().map_or(0, |tool| AROUND + tool.description.len())
}
