//! The parameters of a server's tool, from its JSON Schema. The model reads them in every chat, so what
//! says nothing to it is left out. The server checks the values itself.

use serde_json::{Map, Value};

use crate::tools::added::Wanted;
use crate::tools::hidden::harmless;

/// So that no schema can use up the memory or the chat.
const DEEPEST: usize = 12;
const MOST_PIECES: usize = 3000;
const NOISE: [&str; 7] = ["$schema", "$id", "$comment", "$defs", "definitions", "title", "additionalProperties"];
const ONE_INSIDE: [&str; 2] = ["items", "not"];
const SOME_INSIDE: [&str; 4] = ["anyOf", "oneOf", "allOf", "prefixItems"];

/// `None` for a tool that can't be called in the chat's format.
pub fn parameters(schema: &Value) -> Option<Vec<Wanted>> {
    let mut slim = Slim { root: schema, left: MOST_PIECES };
    let schema = slim.of(schema, 0);
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let all = schema.get("properties").and_then(Value::as_object);
    let wanted = all.into_iter().flatten().map(|(name, about)| {
        // Names stand between the signs of a tag.
        let fits = !name.is_empty() && !name.contains(|letter: char| letter.is_whitespace() || letter.is_control() || "<>=\"".contains(letter));
        fits.then(|| Wanted {
            name: name.clone(),
            required: required.contains(&name.as_str()),
            description: about["description"].as_str().unwrap_or_default().chars().take(200).collect(),
            schema: harmless(&about.to_string()),
            text: is_text(about),
        })
    });
    // Those that must be there come first, as in AnviLLM's own tools.
    let mut wanted = wanted.collect::<Option<Vec<_>>>()?;
    wanted.sort_by_key(|wanted| !wanted.required);
    Some(wanted)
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
}

impl Slim<'_> {
    fn of(&mut self, schema: &Value, depth: usize) -> Value {
        let Some(schema) = schema.as_object().filter(|_| depth < DEEPEST && self.left > 0) else {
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
            let value = match name.as_str() {
                "$ref" => continue,
                name if NOISE.contains(&name) && !value.is_object() || ["$defs", "definitions"].contains(&name) => continue,
                "properties" | "patternProperties" => {
                    let all = value.as_object().into_iter().flatten();
                    Value::Object(all.map(|(name, value)| (name.clone(), self.of(value, depth + 1))).collect())
                }
                name if SOME_INSIDE.contains(&name) => {
                    value.as_array().into_iter().flatten().map(|one| self.of(one, depth + 1)).collect()
                }
                name if ONE_INSIDE.contains(&name) || name == "additionalProperties" => self.of(value, depth + 1),
                _ => value.clone(),
            };
            out.insert(name.clone(), value);
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn json_of(wanted: &Wanted) -> (Value, bool) {
        (serde_json::from_str(&wanted.schema).unwrap(), wanted.text)
    }

    #[test]
    fn only_what_helps_the_model_is_left() {
        let schema = json!({
            "$schema": "http://json-schema.org/draft-07/schema#", "type": "object", "additionalProperties": false,
            "$defs": { "Point": { "title": "Point", "type": "object", "properties": { "x": { "type": "number", "title": "X" } } } },
            "properties": {
                "at": { "$ref": "#/$defs/Point", "description": "Where" },
                "title": { "type": "string", "title": "Title" },
                "maybe": { "anyOf": [{ "type": "string" }, { "type": "null" }], "default": null },
                "either": { "anyOf": [{ "type": "string" }, { "type": "number" }] },
            },
            "required": ["title"],
        });
        let wanted = parameters(&schema).unwrap();
        let names: Vec<_> = wanted.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["title", "at", "either", "maybe"], "a parameter may be called title, and needed ones come first");
        assert_eq!(json_of(&wanted[0]), (json!({ "type": "string" }), true));
        assert_eq!(json_of(&wanted[1]).0, json!({ "type": "object", "description": "Where", "properties": { "x": { "type": "number" } } }));
        assert!(!json_of(&wanted[2]).1 && json_of(&wanted[3]).1);
    }

    #[test]
    fn a_schema_that_wants_to_hurt_stays_small() {
        let branches: Vec<_> = (0..9).map(|_| json!({ "$ref": "#/$defs/A" })).collect();
        let schema = json!({ "$defs": { "A": { "anyOf": branches } }, "properties": { "a": { "$ref": "#/$defs/A" }, "b": { "$ref": "https://x.y/z" } } });
        let wanted = parameters(&schema).unwrap();
        assert!(wanted.iter().map(|one| json_of(one).0.to_string().len()).sum::<usize>() < 200_000);
        assert_eq!(json_of(&wanted[1]).0, json!({}));
        assert!(parameters(&json!({ "properties": { "a>b": {} } })).is_none());
        assert!(parameters(&Value::Null).unwrap().is_empty());
        assert!(!harmless("a <tool_call> b").contains("<tool_call>"));
    }
}
