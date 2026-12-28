//! three.js says that a shape has a value that is not a number, but not which shape. The browser
//! still holds it, so it can be asked.

use std::time::Duration;

use serde_json::json;

use super::session::Session;

const MOST: Duration = Duration::from_secs(2);

/// Looks through the points, and then through what the shape was made from, where the cause is.
const LOOK: &str = r#"function () {
  const array = this?.attributes?.position?.array;
  if (!array) return '';
  let count = 0, first = -1;
  for (let i = 0; i < array.length; i++) if (Number.isNaN(array[i])) { count++; if (first < 0) first = i; }
  if (!count) return '';
  const name = this.name ? ` "${String(this.name).slice(0, 40)}"` : '';
  let text = `It is a ${String(this.type).slice(0, 40)}${name}, and ${count} of its ${array.length} position values are NaN, the first at point ${Math.floor(first / 3)}.`;
  const wrong = value => {
    if (typeof value === 'number') return Number.isNaN(value) ? '' : null;
    const part = value && typeof value === 'object' && ['x', 'y', 'z'].find(part => Number.isNaN(value[part]));
    return part ? '.' + part : null;
  };
  for (const [name, value] of Object.entries(this.parameters ?? {})) {
    const list = Array.isArray(value) ? value : null;
    const at = list ? list.findIndex(one => wrong(one) !== null) : -1;
    if (at >= 0) text += ` It was made from ${name}, where ${name}[${at}]${wrong(list[at])} is NaN (the last is ${name}[${list.length - 1}]).`;
    else if (!list && wrong(value) !== null) text += ` It was made with ${name}${wrong(value)} = NaN.`;
  }
  return text;
}"#;

/// Adds what is known to the errors. Nothing is lost when the page doesn't answer.
pub fn explain(session: &mut Session, tab: &str) {
    for (at, shape) in std::mem::take(&mut session.heard.shapes) {
        let question = json!({ "objectId": shape, "functionDeclaration": LOOK, "returnByValue": true });
        let Ok(answer) = session.ask(tab, "Runtime.callFunctionOn", question, MOST) else { return };
        let text = answer["result"]["value"].as_str().unwrap_or_default();
        if let Some(error) = session.heard.errors.get_mut(at).filter(|_| !text.is_empty()) {
            *error = format!("{error} {text}");
        }
    }
}
