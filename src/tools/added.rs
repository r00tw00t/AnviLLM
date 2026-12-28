//! Tools that other programs offer. For everything else in this folder they are tools like its own,
//! with three differences: they ask every time, they are not kept inside the project's folder, and
//! what they send back counts as something from outside. Where they come from is not known here.

use super::catalog::{Kind, Parameter, Tool, TOOLS};

/// Between the name of the program and that of its tool. No tool of AnviLLM's own has it.
pub const BETWEEN: &str = "__";

pub struct Offer {
    /// `program__tool`, with nothing but letters, numbers, `_` and `-`.
    pub name: String,
    pub description: String,
    pub parameters: Vec<Wanted>,
}

pub struct Wanted {
    pub name: String,
    pub required: bool,
    pub description: String,
    /// JSON Schema, with the description inside. `text` as in [`Kind::Schema`].
    pub schema: String,
    pub text: bool,
}

impl Offer {
    /// How long it is for the model, with the JSON around it.
    pub fn letters(&self) -> usize {
        const AROUND: usize = 110;
        let one = |wanted: &Wanted| 2 * wanted.name.len() + wanted.schema.len() + 7;
        AROUND + self.name.len() + self.description.len() + self.parameters.iter().map(one).sum::<usize>()
    }
}

/// A tool is passed around as `&'static`, like the ones in the catalog. So one that was made once stays
/// in memory until the program ends, a few KB, and is used again when the same one is offered.
#[derive(Default)]
struct Added {
    made: Vec<&'static Tool>,
    offered: Vec<&'static Tool>,
    letters: usize,
}

#[cfg(not(test))]
fn with<T>(work: impl FnOnce(&mut Added) -> T) -> T {
    use std::sync::{Mutex, PoisonError};
    static ADDED: Mutex<Added> = Mutex::new(Added { made: Vec::new(), offered: Vec::new(), letters: 0 });
    work(&mut ADDED.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tests run side by side, and most of them count the tools.
#[cfg(test)]
fn with<T>(work: impl FnOnce(&mut Added) -> T) -> T {
    thread_local!(static ADDED: std::cell::RefCell<Added> = std::cell::RefCell::default());
    ADDED.with_borrow_mut(work)
}

/// These, and no others, from now on.
pub fn offer(offers: Vec<Offer>) {
    with(|added| {
        added.letters = offers.iter().map(Offer::letters).sum();
        added.offered = offers.into_iter().map(|offer| added.make(offer)).collect();
    });
}

pub fn offered() -> Vec<&'static Tool> {
    with(|added| added.offered.clone())
}

pub fn is_offered() -> bool {
    with(|added| !added.offered.is_empty())
}

/// What the model reads about them before every chat.
pub fn letters() -> usize {
    with(|added| added.letters)
}

/// Whether a tool comes from another program. Anything that is not known counts as that.
pub fn is_added(tool: &Tool) -> bool {
    !TOOLS.iter().any(|own| own.name == tool.name)
}

/// What the model may use now.
pub fn find(name: &str) -> Option<&'static Tool> {
    with(|added| added.offered.iter().find(|tool| tool.name == name).copied())
}

/// One from a saved chat, whose program may be gone. It only has a name then.
pub fn known(name: &str) -> Option<&'static Tool> {
    if !name.contains(BETWEEN) {
        return None;
    }
    with(|added| {
        let known = added.offered.iter().chain(&added.made).find(|tool| tool.name == name).copied();
        Some(known.unwrap_or_else(|| {
            added.make(Offer { name: name.to_owned(), description: String::new(), parameters: Vec::new() })
        }))
    })
}

impl Added {
    fn make(&mut self, offer: Offer) -> &'static Tool {
        if let Some(same) = self.made.iter().find(|tool| is_same(tool, &offer)) {
            return same;
        }
        let shown = offer.name.replacen(BETWEEN, ": ", 1);
        let parameters: Vec<_> = offer.parameters.into_iter().map(|wanted| Parameter {
            name: keep(wanted.name),
            required: wanted.required,
            kind: Kind::Schema { json: keep(wanted.schema), text: wanted.text },
            description: keep(wanted.description),
        }).collect();
        let tool: &'static Tool = Box::leak(Box::new(Tool {
            name: keep(offer.name),
            doing: keep(format!("Using {shown}")),
            done: keep(format!("Used {shown}")),
            wish: keep(format!("use {shown}")),
            failed: keep(format!("Failed: {shown}")),
            subject: "",
            changes_files: false,
            description: keep(offer.description),
            parameters: Vec::leak(parameters),
        }));
        self.made.push(tool);
        tool
    }
}

fn keep(text: String) -> &'static str {
    String::leak(text)
}

fn is_same(tool: &Tool, offer: &Offer) -> bool {
    let same = |(old, new): (&Parameter, &Wanted)| {
        old.name == new.name
            && old.required == new.required
            && old.description == new.description
            && matches!(old.kind, Kind::Schema { json, text } if json == new.schema && text == new.text)
    };
    tool.name == offer.name
        && tool.description == offer.description
        && tool.parameters.len() == offer.parameters.len()
        && tool.parameters.iter().zip(&offer.parameters).all(same)
}

#[cfg(test)]
mod tests;
