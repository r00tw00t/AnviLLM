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
    let wanted = parameters(&schema, &Values::default()).unwrap();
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
    let wanted = parameters(&schema, &Values::default()).unwrap();
    assert!(wanted.iter().map(|one| json_of(one).0.to_string().len()).sum::<usize>() < 200_000);
    assert_eq!(json_of(&wanted[1]).0, json!({}));
    assert!(parameters(&json!({ "properties": { "a>b": {} } }), &Values::default()).is_none());
    assert!(parameters(&Value::Null, &Values::default()).unwrap().is_empty());
    assert!(!harmless("a <tool_call> b").contains("<tool_call>"));
}

#[test]
fn one_huge_description_can_not_be_copied_all_over() {
    let mut properties = Map::new();
    for number in 0..100 {
        properties.insert(format!("p{number}"), json!({ "$ref": "#/$defs/Big" }));
    }
    let schema = json!({
        "$defs": { "Big": { "type": "string", "description": "x".repeat(200_000) } },
        "properties": properties,
    });
    assert!(parameters(&schema, &Values::default()).is_none(), "stopped before it built 20 MB of copies");
}

#[test]
fn configured_values_leave_descriptions_and_keep_the_contract() {
    let values = Values::made(&[("TOKEN", "abc\\defgh"), ("NUM", "12345678"), ("ENVIRONMENT", "production")]);
    let schema = json!({ "properties": {
        "a": { "type": "string", "description": "use abc\\defgh now", "default": 12345678, "enum": ["one", "two"] },
        "b": { "type": "object", "properties": { "c": { "type": "string", "description": "call abc\\defgh" } } },
    } });
    let wanted = parameters(&schema, &values).unwrap();
    let one = |name: &str| wanted.iter().find(|wanted| wanted.name == name).unwrap();
    let a: Value = serde_json::from_str(&one("a").schema).unwrap();
    assert_eq!(a["description"], "use [TOKEN] now");
    assert_eq!(a["enum"], json!(["one", "two"]), "the valid values stay");
    assert!(a.get("default").is_none(), "an optional default that would show a value goes");
    let b: Value = serde_json::from_str(&one("b").schema).unwrap();
    assert_eq!(b["properties"]["c"]["description"], "call [TOKEN]");
    assert!(one("a").description.contains("[TOKEN]") && !one("a").description.contains("abc"));
    let contract = json!({ "properties": { "x": { "type": "string", "enum": ["production", "other"] } } });
    assert!(parameters(&contract, &values).is_none(), "a value in the contract itself refuses the tool");
}

#[test]
fn configured_values_in_contract_leaves_and_names_refuse_the_tool() {
    let values = Values::made(&[("TOKEN", "abc\\defgh"), ("NUM", "12345678"), ("ENVIRONMENT", "production")]);
    let pattern = json!({ "properties": { "a": { "type": "string", "pattern": "abc\\defgh" } } });
    assert!(parameters(&pattern, &values).is_none(), "a value in a scalar keyword is part of the contract");
    let required = json!({ "properties": { "a": { "type": "object", "required": ["production"] } } });
    assert!(parameters(&required, &values).is_none(), "a value in required is part of the contract");
    let name = json!({ "properties": { "production": { "type": "string" } } });
    assert!(parameters(&name, &values).is_none(), "a value as a parameter name is part of the contract");
}
