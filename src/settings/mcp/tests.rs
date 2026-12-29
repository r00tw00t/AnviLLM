use super::form::{preserved_values, read_values};
use super::total;
use super::values::{forget_old, keep_values};
use crate::mcp::{paste, secrets, Listed, Server};

#[test]
fn values_are_read_line_by_line() {
    let values = read_values(" TOKEN = a=b \n\nPATH_TO=C:\\x y\n").unwrap();
    assert_eq!(values, [("TOKEN".to_owned(), "a=b".to_owned()), ("PATH_TO".to_owned(), "C:\\x y".to_owned())]);
    assert!(read_values("").unwrap().is_empty());
    let problem = read_values("my-secret").unwrap_err();
    assert!(!problem.contains("my-secret"), "a secret is not repeated");
    assert!(read_values("A=1\nA=2").is_err() && read_values("=1").is_err());
}

#[test]
fn much_is_only_said_when_it_is_much() {
    assert_eq!(total(&[], None), "");
    assert_eq!(total(&[1000], Some(32_768)), "", "one server says it itself");
    assert!(total(&[600, 400], Some(32_768)).contains("1000 tokens"));
    assert!(!total(&[600, 400], Some(32_768)).contains('%') && !total(&[9000, 1], None).contains('%'));
    assert!(total(&[6000], Some(32_768)).contains("18% of the context"));
}

#[test]
fn cached_tools_stay_only_while_the_command_stays() {
    let mut old = Server::new("srv", "npx", vec!["a".to_owned()]);
    let tool = Listed { name: "t".to_owned(), description: String::new(), schema: serde_json::json!({}) };
    old.tools = vec![tool];
    let values = Vec::new();
    assert!(keep_values(Server::new("srv", "npx", vec!["b".to_owned()]), &values, Some(&old)).unwrap().server.tools.is_empty());
    assert_eq!(keep_values(Server::new("srv", "npx", vec!["a".to_owned()]), &values, Some(&old)).unwrap().server.tools.len(), 1);
}

#[test]
fn a_bad_value_leaves_every_other_one_as_it_was() {
    let mut old = Server::new("form-test", "x", Vec::new());
    old.values = vec!["TOKEN".to_owned()];
    secrets::save("form-test", "TOKEN", "first value").unwrap();
    let values = vec![("TOKEN".to_owned(), "second value".to_owned()), ("SECOND".to_owned(), "two\nlines".to_owned())];
    let why = keep_values(Server::new("form-test", "x", Vec::new()), &values, Some(&old)).unwrap_err();
    assert!(why.contains("SECOND"), "{why}");
    assert_eq!(secrets::load("form-test", "TOKEN").as_deref(), Some("first value"));
    secrets::forget("form-test", "TOKEN");
}

#[test]
fn cleanup_keeps_a_value_the_final_list_still_uses() {
    let mut old = Server::new("z-old", "x", Vec::new());
    old.values = vec!["TOKEN".to_owned()];
    secrets::save("z-old", "TOKEN", "before").unwrap();
    let first = keep_values(Server::new("a-new", "x", Vec::new()), &vec![("TOKEN".to_owned(), "a-value".to_owned())], Some(&old)).unwrap();
    let second = keep_values(Server::new("z-old", "x", Vec::new()), &vec![("TOKEN".to_owned(), "z-value".to_owned())], Some(&old)).unwrap();
    forget_old(&[first, second]);
    assert_eq!(secrets::load("z-old", "TOKEN").as_deref(), Some("z-value"));
    assert_eq!(secrets::load("a-new", "TOKEN").as_deref(), Some("a-value"));
    secrets::forget("z-old", "TOKEN");
    secrets::forget("a-new", "TOKEN");
}

#[test]
fn imported_values_keep_their_spaces_while_untouched() {
    let found = paste::read(r#"{"mcpServers":{"x":{"command":"x","env":{"TOKEN":"  spaced  "}}}}"#).unwrap();
    let (_, values) = &found[0];
    let shown = values.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("\n");
    assert_eq!(preserved_values(Some(&found[0]), &shown).unwrap(), *values);
    assert_eq!(preserved_values(Some(&found[0]), "TOKEN = spaced").unwrap(), [("TOKEN".to_owned(), "spaced".to_owned())]);
}
