//! Key order and nesting of pulled files, so a pull right after a push changes no lines.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex_lite::Regex;
use serde_json::{Map, Value};

static PLURAL_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"_(zero|one|two|few|many|other)$").unwrap());

fn base(key: &str) -> &str {
    match PLURAL_SUFFIX.find(key) {
        Some(m) => &key[..m.start()],
        None => key,
    }
}

/// Dotted paths of every leaf, in document order. Arrays are leaves.
pub fn flatten_paths(node: &Map<String, Value>) -> Vec<String> {
    fn walk(node: &Map<String, Value>, prefix: &str, out: &mut Vec<String>) {
        for (key, value) in node {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match value {
                Value::Object(child) => walk(child, &path, out),
                _ => out.push(path),
            }
        }
    }
    let mut out = Vec::new();
    walk(node, "", &mut out);
    out
}

fn template_has_object(template: &Map<String, Value>, parts: &[&str]) -> bool {
    let mut node = template;
    for part in parts {
        match node.get(*part) {
            Some(Value::Object(child)) => node = child,
            _ => return false,
        }
    }
    true
}

/// Orders the flat keys from the server like the template file: known keys keep their place,
/// a new plural form goes after its siblings, other new keys go last in server order.
/// A nested template gets the output nested the same way.
pub fn arrange_like(document: &Map<String, Value>, template: Option<&Map<String, Value>>) -> Map<String, Value> {
    let Some(template) = template else {
        return document.clone();
    };
    let paths = flatten_paths(template);
    let rank: HashMap<&str, f64> = paths.iter().enumerate().map(|(i, p)| (p.as_str(), i as f64)).collect();
    let mut last_sibling: HashMap<&str, f64> = HashMap::new();
    for (i, p) in paths.iter().enumerate() {
        last_sibling.insert(base(p), i as f64);
    }
    let mut ordered: Vec<(&String, f64, usize)> = document
        .keys()
        .enumerate()
        .map(|(index, key)| {
            let position = rank
                .get(key.as_str())
                .copied()
                .or_else(|| last_sibling.get(base(key)).map(|i| i + 0.5))
                .unwrap_or((paths.len() + index) as f64);
            (key, position, index)
        })
        .collect();
    ordered.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));

    let nested = paths.iter().any(|p| !template.contains_key(p));
    if !nested {
        return ordered
            .into_iter()
            .map(|(k, _, _)| (k.clone(), document[k].clone()))
            .collect();
    }
    let mut out = Map::new();
    for (key, _, _) in ordered {
        // Only nest along paths the template nests; a dotted key the template keeps flat stays flat.
        let parts: Vec<&str> = key.split('.').collect();
        let mut node = &mut out;
        let mut consumed = 0;
        for i in 0..parts.len().saturating_sub(1) {
            if !template_has_object(template, &parts[..=i]) {
                break;
            }
            if !matches!(node.get(parts[i]), None | Some(Value::Object(_))) {
                break;
            }
            node = node
                .entry(parts[i].to_string())
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .expect("checked above");
            consumed = i + 1;
        }
        node.insert(parts[consumed..].join("."), document[key].clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn keeps_template_order_and_puts_plural_forms_with_siblings() {
        let template = obj(json!({ "b": "", "items_one": "", "items_other": "", "a": "" }));
        let document =
            obj(json!({ "a": "A", "new": "N", "items_few": "F", "items_one": "1", "b": "B", "items_other": "O" }));
        let out = arrange_like(&document, Some(&template));
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(keys, ["b", "items_one", "items_other", "items_few", "a", "new"]);
    }

    #[test]
    fn nests_like_the_template_only() {
        let template = obj(json!({ "menu": { "play": "", "quit": "" }, "dotted.key": "" }));
        let document = obj(json!({ "menu.quit": "Q", "menu.play": "P", "dotted.key": "D", "menu.new.deep": "X" }));
        let out = arrange_like(&document, Some(&template));
        assert_eq!(
            Value::Object(out),
            json!({ "menu": { "play": "P", "quit": "Q", "new.deep": "X" }, "dotted.key": "D" })
        );
    }

    #[test]
    fn without_template_returns_server_order() {
        let document = obj(json!({ "z": "1", "a": "2" }));
        assert_eq!(arrange_like(&document, None), document);
    }
}
