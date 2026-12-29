//! The parameters of a server's tool, from its JSON Schema. The model reads them in every chat, so what
//! says nothing to it is left out. The server checks the values itself.

use serde_json::{Map, Value};

use super::offer::LARGEST;
use super::secrets::Values;
use crate::tools::added::Wanted;
use crate::tools::hidden::harmless;

/// So that no schema can use up the memory or the chat.
const DEEPEST: usize = 12;
const MOST_PIECES: usize = 3000;
/// The whole expanded schema stays below what a tool may take in every chat.
const MOST_BYTES: usize = LARGEST;
const NOISE: [&str; 7] = ["$schema", "$id", "$comment", "$defs", "definitions", "title", "additionalProperties"];
const ONE_INSIDE: [&str; 2] = ["items", "not"];
const SOME_INSIDE: [&str; 4] = ["anyOf", "oneOf", "allOf", "prefixItems"];

/// `None` for a tool that can't be called in the chat's format.
pub fn parameters(schema: &Value, values: &Values) -> Option<Vec<Wanted>> {
    let mut slim = Slim { root: schema, left: MOST_PIECES, bytes: MOST_BYTES, over: false };
    let schema = slim.of(schema, 0);
    if slim.over {
        return None;
    }
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let all = schema.get("properties").and_then(Value::as_object);
    let wanted = all.into_iter().flatten().map(|(name, about)| {
        // Names stand between the signs of a tag.
        let fits = !name.is_empty() && !name.contains(|letter: char| letter.is_whitespace() || letter.is_control() || "<>=\"".contains(letter));
        if !fits || values.appears_in(name) {
            return None;
        }
        let mut about = about.clone();
        if !redact(&mut about, values) {
            return None;
        }
        let description = about["description"].as_str().unwrap_or_default().to_owned();
        Some(Wanted {
            name: name.clone(),
            required: required.contains(&name.as_str()),
            description: description.chars().take(200).collect(),
            schema: harmless(&about.to_string()),
            text: is_text(&about),
        })
    });
    // Those that must be there come first, as in AnviLLM's own tools.
    let mut wanted = wanted.collect::<Option<Vec<_>>>()?;
    wanted.sort_by_key(|wanted| !wanted.required);
    Some(wanted)
}

/// Takes configured values out of descriptions and optional notes, never out of what says which
/// arguments are valid. False when a value would be shown by the contract itself.
fn redact(value: &mut Value, values: &Values) -> bool {
    match value {
        Value::Object(map) => {
            for key in map.keys().cloned().collect::<Vec<_>>() {
                if values.appears_in(&key) {
                    return false;
                }
                let Some(item) = map.get_mut(&key) else { continue };
                if key == "properties" || key == "patternProperties" {
                    let Value::Object(children) = item else { return false };
                    for (name, child) in children.iter_mut() {
                        if values.appears_in(name) || !redact(child, values) {
                            return false;
                        }
                    }
                    continue;
                }
                match key.as_str() {
                    "enum" | "const" => {
                        if leaks(item, values) {
                            return false;
                        }
                    }
                    "default" | "examples" | "example" => {
                        if leaks(item, values) {
                            map.remove(&key);
                        }
                    }
                    "description" => {
                        if let Value::String(text) = item {
                            *text = values.take_out_of(text.clone());
                        } else if !redact(item, values) {
                            return false;
                        }
                    }
                    _ => {
                        if !redact(item, values) {
                            return false;
                        }
                    }
                }
            }
            true
        }
        Value::Array(items) => items.iter_mut().all(|item| redact(item, values)),
        _ => !leaks(value, values),
    }
}

/// Whether any text of this value is a configured value, before it is written as JSON.
fn leaks(value: &Value, values: &Values) -> bool {
    match value {
        Value::String(text) => values.appears_in(text),
        Value::Array(all) => all.iter().any(|one| leaks(one, values)),
        Value::Object(all) => all.iter().any(|(key, one)| values.appears_in(key) || leaks(one, values)),
        other => values.appears_in(&other.to_string()),
    }
}

/// Whether every value is a plain text, so `5` means the letter and not the number.
fn is_text(schema: &Value) -> bool {
    let kinds = |kind: &Value| kind.as_str().map(|kind| vec![kind.to_owned()]).or_else(|| Some(kind.as_array()?.iter().filter_map(Value::as_str).map(str::to_owned).collect()));
    if let Some(kinds) = schema.get("type").and_then(kinds) {
        return kinds.iter().any(|kind| kind == "string") && kinds.iter().all(|kind| kind == "string" || kind == "null");
    }
    if let Some(all) = schema.get("enum").and_then(Value::as_array) {
        return !all.is_empty() && all.iter().all(Value::is_string);
    }
    let any = ["anyOf", "oneOf"].iter().find_map(|name| schema.get(name)?.as_array());
    let any: Vec<_> = any.into_iter().flatten().filter(|one| one["type"] != "null").collect();
    !any.is_empty() && any.into_iter().all(is_text)
}

struct Slim<'a> {
    root: &'a Value,
    left: usize,
    bytes: usize,
    over: bool,
}

impl Slim<'_> {
    /// Takes room for a piece that goes into the schema, or says that it does not fit.
    fn fits(&mut self, bytes: usize) -> bool {
        if self.over {
            return false;
        }
        if bytes > self.bytes {
            self.over = true;
        } else {
            self.bytes -= bytes;
        }
        !self.over
    }

    fn of(&mut self, schema: &Value, depth: usize) -> Value {
        let Some(schema) = schema.as_object().filter(|_| depth < DEEPEST && self.left > 0 && !self.over) else {
            return if schema.is_boolean() { schema.clone() } else { Value::Object(Map::new()) };
        };
        self.left -= 1;
        let mut out = Map::new();
        // Only what is inside this schema. Nothing is ever fetched.
        let inside = schema.get("$ref").and_then(Value::as_str).and_then(|place| self.root.pointer(place.strip_prefix('#')?));
        if let Some(Value::Object(found)) = inside.map(|inside| self.of(inside, depth + 1)) {
            out = found;
        }
        for (name, value) in schema {
            if self.over {
                break;
            }
            let value = match name.as_str() {
                "$ref" => continue,
                name if NOISE.contains(&name) && !value.is_object() || ["$defs", "definitions"].contains(&name) => continue,
                "properties" | "patternProperties" => {
                    let mut map = Map::new();
                    for (name, value) in value.as_object().into_iter().flatten() {
                        if !self.fits(name.len() + 4) {
                            break;
                        }
                        map.insert(name.clone(), self.of(value, depth + 1));
                    }
                    Value::Object(map)
                }
                name if SOME_INSIDE.contains(&name) => {
                    let mut list = Vec::new();
                    for one in value.as_array().into_iter().flatten() {
                        if !self.fits(1) {
                            break;
                        }
                        list.push(self.of(one, depth + 1));
                    }
                    Value::Array(list)
                }
                name if ONE_INSIDE.contains(&name) || name == "additionalProperties" => {
                    if !self.fits(4) {
                        break;
                    }
                    self.of(value, depth + 1)
                }
                _ => {
                    if !self.fits(weight(value)) {
                        break;
                    }
                    value.clone()
                }
            };
            if self.over || !self.fits(name.len() + 4) {
                break;
            }
            out.insert(name.clone(), value);
        }
        if self.over { Value::Object(Map::new()) } else { Value::Object(out) }
    }
}

/// What a value takes written as JSON, without building it.
fn weight(value: &Value) -> usize {
    match value {
        Value::String(text) => text.len() + 2,
        Value::Array(all) => 2 + all.iter().map(|one| weight(one) + 1).sum::<usize>(),
        Value::Object(all) => 2 + all.iter().map(|(name, one)| name.len() + weight(one) + 4).sum::<usize>(),
        other => other.to_string().len(),
    }
}

#[cfg(test)]
mod tests;
