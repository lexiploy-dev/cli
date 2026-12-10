//! Converters from i18next JSON (what Lexiploy stores) to native mobile and gettext formats.
//! Used by `lexiploy pull --to <format> --out <dir>`. Lexiploy stays the source of truth:
//! these files are generated, do not edit them by hand.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex_lite::{Captures, Regex};
use serde_json::{Map, Value};

pub const FORMATS: [&str; 4] = ["android", "ios", "arb", "po"];

const CATEGORY_ORDER: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

static PLURAL_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"_(zero|one|two|few|many|other)$").unwrap());
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*([\w.-]+)\s*\}\}").unwrap());
static COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*count\s*\}\}").unwrap());

/// One entry after plural folding: a plain string, or plural forms keyed by category.
enum Entry {
    Text(String),
    Plural(Vec<(String, String)>),
}

impl Entry {
    fn form(&self, category: &str) -> Option<&str> {
        match self {
            Entry::Plural(forms) => forms.iter().find(|(c, _)| c == category).map(|(_, v)| v.as_str()),
            Entry::Text(_) => None,
        }
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        other => other.to_string(),
    }
}

/// `{key: value}` with `_one`/`_few`… folded into `{base: {one, few, …}}`, in first-seen order.
fn group(flat: &Map<String, Value>) -> Vec<(String, Entry)> {
    let mut out: Vec<(String, Entry)> = Vec::new();
    for (key, value) in flat {
        if let Some(m) = PLURAL_SUFFIX.captures(key) {
            let base = &key[..key.len() - m[0].len()];
            let category = m[1].to_string();
            match out.iter_mut().find(|(k, _)| k == base) {
                Some((_, Entry::Plural(forms))) => match forms.iter_mut().find(|(c, _)| *c == category) {
                    Some(form) => form.1 = text_of(value),
                    None => forms.push((category, text_of(value))),
                },
                Some((_, entry)) => *entry = Entry::Plural(vec![(category, text_of(value))]),
                None => out.push((base.to_string(), Entry::Plural(vec![(category, text_of(value))]))),
            }
        } else if !out.iter().any(|(k, _)| k == key) {
            out.push((key.clone(), Entry::Text(text_of(value))));
        }
    }
    // Flutter ICU and iOS stringsdict require an "other" form; Lexiploy stores ru/uk as one/few/many.
    for (_, entry) in out.iter_mut() {
        if let Entry::Plural(forms) = entry {
            if !forms.iter().any(|(c, _)| c == "other") {
                let pick = |c: &str| forms.iter().find(|(k, _)| k == c).map(|(_, v)| v.clone());
                let other = pick("many")
                    .or_else(|| pick("few"))
                    .or_else(|| forms.last().map(|(_, v)| v.clone()));
                forms.push(("other".into(), other.unwrap_or_default()));
            }
        }
    }
    out
}

/// Variables in order of first appearance, count excluded.
fn variables(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for c in PLACEHOLDER.captures_iter(text) {
        let name = &c[1];
        if name != "count" && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

fn plural_values(forms: &[(String, String)]) -> String {
    forms.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>().join(" ")
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Format arguments: count first (when present), then the other variables in order of appearance.
fn argument_order(text: &str) -> Vec<String> {
    let mut order = Vec::new();
    if COUNT.is_match(text) {
        order.push("count".to_string());
    }
    order.extend(variables(text));
    order
}

/// 1-based position of a name in the argument list, 0 when absent.
fn position(order: &[String], name: &str) -> usize {
    order.iter().position(|n| n == name).map_or(0, |i| i + 1)
}

fn substitute(text: &str, order: &[String], count_spec: &str, other_spec: &str) -> String {
    PLACEHOLDER
        .replace_all(text, |c: &Captures| {
            let name = &c[1];
            let spec = if name == "count" { count_spec } else { other_spec };
            format!("%{}${}", position(order, name), spec)
        })
        .into_owned()
}

// Android: res/values[-xx]/strings_<ns>.xml. Names: dots → underscores. {{var}} → %N$s, {{count}} → %d.
fn android_text(text: &str, order: &[String]) -> String {
    // A literal % must be %% once the string carries format arguments.
    let escaped = if order.is_empty() {
        text.to_string()
    } else {
        text.replace('%', "%%")
    };
    let mut value = xml(&substitute(&escaped, order, "d", "s"))
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    if value.starts_with('@') || value.starts_with('?') {
        value.insert(0, '\\');
    }
    value
}

pub fn android_name(key: &str) -> String {
    let mut name = String::new();
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            name.push(ch);
        } else {
            // One underscore per UTF-16 unit, as the JavaScript CLI did.
            for _ in 0..ch.len_utf16() {
                name.push('_');
            }
        }
    }
    if name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name
    } else {
        format!("k_{name}")
    }
}

fn to_android(flat: &Map<String, Value>) -> String {
    let mut lines = vec![
        r#"<?xml version="1.0" encoding="utf-8"?>"#.to_string(),
        "<!-- Generated by lexiploy pull. Do not edit. -->".to_string(),
        "<resources>".to_string(),
    ];
    for (key, entry) in group(flat) {
        match &entry {
            Entry::Text(value) => lines.push(format!(
                r#"    <string name="{}">{}</string>"#,
                android_name(&key),
                android_text(value, &argument_order(value))
            )),
            Entry::Plural(forms) => {
                let mut order = vec!["count".to_string()];
                order.extend(variables(&plural_values(forms)));
                lines.push(format!(r#"    <plurals name="{}">"#, android_name(&key)));
                for category in CATEGORY_ORDER {
                    if let Some(form) = entry.form(category) {
                        lines.push(format!(
                            r#"        <item quantity="{category}">{}</item>"#,
                            android_text(form, &order)
                        ));
                    }
                }
                lines.push("    </plurals>".to_string());
            }
        }
    }
    lines.push("</resources>".to_string());
    lines.push(String::new());
    lines.join("\n")
}

fn android_dir(locale: &str, source: &str) -> String {
    if locale == source {
        return "values".into();
    }
    let mut parts = locale.split('-');
    let lang = parts.next().unwrap_or_default();
    match parts.next() {
        Some(region) => format!("values-{lang}-r{}", region.to_uppercase()),
        None => format!("values-{lang}"),
    }
}

// iOS: <locale>.lproj/<ns>.strings (+ .stringsdict for plurals). {{var}} → %N$@, {{count}} → %ld.
fn ios_text(text: &str, order: &[String]) -> String {
    let escaped = if order.is_empty() {
        text.to_string()
    } else {
        text.replace('%', "%%")
    };
    substitute(&escaped, order, "ld", "@")
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn to_ios(flat: &Map<String, Value>) -> (String, Option<String>) {
    let mut strings = vec![
        "/* Generated by lexiploy pull. Do not edit. */".to_string(),
        String::new(),
    ];
    let mut dict: Vec<String> = Vec::new();
    for (key, entry) in group(flat) {
        match &entry {
            Entry::Text(value) => {
                strings.push(format!(
                    r#""{}" = "{}";"#,
                    ios_text(&key, &[]),
                    ios_text(value, &argument_order(value))
                ));
            }
            Entry::Plural(forms) => {
                let mut order = vec!["count".to_string()];
                order.extend(variables(&plural_values(forms)));
                for line in [
                    format!("    <key>{}</key>", xml(&key)),
                    "    <dict>".into(),
                    "        <key>NSStringLocalizedFormatKey</key>".into(),
                    "        <string>%#@value@</string>".into(),
                    "        <key>value</key>".into(),
                    "        <dict>".into(),
                    "            <key>NSStringFormatSpecTypeKey</key>".into(),
                    "            <string>NSStringPluralRuleType</string>".into(),
                    "            <key>NSStringFormatValueTypeKey</key>".into(),
                    "            <string>ld</string>".into(),
                ] {
                    dict.push(line);
                }
                for category in CATEGORY_ORDER {
                    if let Some(form) = entry.form(category) {
                        dict.push(format!("            <key>{category}</key>"));
                        dict.push(format!(
                            "            <string>{}</string>",
                            xml(&ios_text(form, &order).replace("\\\"", "\""))
                        ));
                    }
                }
                dict.push("        </dict>".into());
                dict.push("    </dict>".into());
            }
        }
    }
    let plist = (!dict.is_empty()).then(|| {
        let mut lines = vec![
            r#"<?xml version="1.0" encoding="UTF-8"?>"#.to_string(),
            r#"<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">"#
                .into(),
            r#"<plist version="1.0">"#.into(),
            "<dict>".into(),
        ];
        lines.extend(dict);
        lines.extend(["</dict>".to_string(), "</plist>".into(), String::new()]);
        lines.join("\n")
    });
    (format!("{}\n", strings.join("\n")), plist)
}

// Flutter: app_<locale>.arb. Keys → lowerCamelCase, {{var}} → {var}, plurals → ICU.
pub fn arb_name(key: &str) -> String {
    let mut name = String::new();
    for (index, part) in key
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .enumerate()
    {
        let (first, rest) = part.split_at(1);
        if index == 0 {
            name.push_str(&first.to_ascii_lowercase());
        } else {
            name.push_str(&first.to_ascii_uppercase());
        }
        name.push_str(rest);
    }
    if name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name
    } else {
        format!("k{name}")
    }
}

fn icu_text(text: &str) -> String {
    PLACEHOLDER
        .replace_all(&text.replace('\'', "''"), |c: &Captures| {
            format!("{{{}}}", arb_name(&c[1]))
        })
        .into_owned()
}

fn placeholders(vars: &[String], with_count: bool) -> Map<String, Value> {
    let mut map = Map::new();
    if with_count {
        map.insert("count".into(), serde_json::json!({ "type": "int" }));
    }
    for v in vars {
        map.insert(arb_name(v), Value::Object(Map::new()));
    }
    map
}

fn to_arb(flat: &Map<String, Value>, locale: &str, with_meta: bool) -> String {
    let mut out = Map::new();
    out.insert("@@locale".into(), Value::String(locale.replacen('-', "_", 1)));
    for (key, entry) in group(flat) {
        let name = arb_name(&key);
        match &entry {
            Entry::Text(value) => {
                out.insert(name.clone(), Value::String(icu_text(value)));
                if with_meta {
                    let vars = variables(value);
                    let mut meta = Map::new();
                    meta.insert("description".into(), Value::String(key.clone()));
                    if !vars.is_empty() {
                        meta.insert("placeholders".into(), Value::Object(placeholders(&vars, false)));
                    }
                    out.insert(format!("@{name}"), Value::Object(meta));
                }
            }
            Entry::Plural(forms) => {
                let parts: Vec<String> = CATEGORY_ORDER
                    .iter()
                    .filter_map(|c| entry.form(c).map(|v| format!("{c}{{{}}}", icu_text(v))))
                    .collect();
                out.insert(
                    name.clone(),
                    Value::String(format!("{{count, plural, {}}}", parts.join(" "))),
                );
                if with_meta {
                    let vars = variables(&plural_values(forms));
                    let mut meta = Map::new();
                    meta.insert("description".into(), Value::String(key.clone()));
                    meta.insert("placeholders".into(), Value::Object(placeholders(&vars, true)));
                    out.insert(format!("@{name}"), Value::Object(meta));
                }
            }
        }
    }
    format!("{}\n", crate::json::pretty(&Value::Object(out)))
}

// gettext: <locale>/LC_MESSAGES/<ns>.po. msgid is the key, so code calls gettext("menu.play").
fn po_plural_rule(lang: &str) -> &'static str {
    match lang {
        "ru" | "uk" => {
            "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);"
        }
        "pl" => "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);",
        "cs" => "nplurals=3; plural=(n==1) ? 0 : (n>=2 && n<=4) ? 1 : 2;",
        "fr" => "nplurals=2; plural=(n > 1);",
        "ja" | "zh" | "ko" => "nplurals=1; plural=0;",
        _ => "nplurals=2; plural=(n != 1);",
    }
}

fn po(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
    )
}

fn to_po(flat: &Map<String, Value>, locale: &str) -> String {
    let lang = locale.split('-').next().unwrap_or_default();
    let rule = po_plural_rule(lang);
    let forms: &[&str] = match &rule[9..10] {
        "3" => &["one", "few", "many"],
        "1" => &["other"],
        _ => &["one", "other"],
    };
    let mut lines: Vec<String> = vec![
        r#"msgid """#.into(),
        r#"msgstr """#.into(),
        r#""Project-Id-Version: lexiploy\n""#.into(),
        r#""MIME-Version: 1.0\n""#.into(),
        r#""Content-Type: text/plain; charset=UTF-8\n""#.into(),
        r#""Content-Transfer-Encoding: 8bit\n""#.into(),
        format!(r#""Language: {}\n""#, locale.replacen('-', "_", 1)),
        format!(r#""Plural-Forms: {rule}\n""#),
        r#""X-Generator: lexiploy pull\n""#.into(),
        String::new(),
    ];
    for (key, entry) in group(flat) {
        match &entry {
            Entry::Text(value) => {
                lines.extend([
                    format!("msgid {}", po(&key)),
                    format!("msgstr {}", po(value)),
                    String::new(),
                ]);
            }
            Entry::Plural(_) => {
                lines.push(format!("msgid {}", po(&key)));
                lines.push(format!("msgid_plural {}", po(&format!("{key}_plural"))));
                for (index, category) in forms.iter().enumerate() {
                    let value = entry.form(category).or_else(|| entry.form("other")).unwrap_or("");
                    lines.push(format!("msgstr[{index}] {}", po(value)));
                }
                lines.push(String::new());
            }
        }
    }
    lines.join("\n")
}

/// Writes one locale/namespace in the given format under `out`; returns the written paths.
pub fn write_format(
    format: &str,
    out: &Path,
    locale: &str,
    namespace: &str,
    flat: &Map<String, Value>,
    source: &str,
) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    let mut put = |path: PathBuf, text: &str| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
        Ok(())
    };
    let locale_u = locale.replacen('-', "_", 1);
    match format {
        "android" => {
            let file = if namespace == "common" {
                "strings.xml".to_string()
            } else {
                format!("strings_{namespace}.xml")
            };
            put(out.join(android_dir(locale, source)).join(file), &to_android(flat))?;
        }
        "ios" => {
            let (strings, plist) = to_ios(flat);
            let name = if namespace == "common" {
                "Localizable"
            } else {
                namespace
            };
            let dir = out.join(format!("{locale}.lproj"));
            put(dir.join(format!("{name}.strings")), &strings)?;
            if let Some(plist) = plist {
                put(dir.join(format!("{name}.stringsdict")), &plist)?;
            }
        }
        "arb" => {
            let file = if namespace == "common" {
                format!("app_{locale_u}.arb")
            } else {
                format!("{namespace}_{locale_u}.arb")
            };
            put(out.join(file), &to_arb(flat, locale, locale == source))?;
        }
        "po" => put(
            out.join(&locale_u).join("LC_MESSAGES").join(format!("{namespace}.po")),
            &to_po(flat, locale),
        )?,
        _ => return Err(format!("Unknown format {format}. Available: {}", FORMATS.join(", "))),
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flat(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn names() {
        assert_eq!(android_name("menu.play"), "menu_play");
        assert_eq!(android_name("1st"), "k_1st");
        assert_eq!(arb_name("menu.play_now"), "menuPlayNow");
        assert_eq!(arb_name("Title"), "title");
        assert_eq!(arb_name("2fa.code"), "k2faCode");
    }

    #[test]
    fn android_plurals_and_arguments() {
        let text = to_android(&flat(json!({
            "greet": "Hi {{name}}, 100%",
            "items_one": "{{count}} item in {{box}}",
            "items_few": "{{count}} items",
            "items_many": "{{count}} itemz",
            "at": "@home"
        })));
        assert!(text.contains(r#"<string name="greet">Hi %1$s, 100%%</string>"#));
        assert!(text.contains(r#"<item quantity="one">%1$d item in %2$s</item>"#));
        assert!(text.contains(r#"<item quantity="other">%1$d itemz</item>"#));
        assert!(text.contains(r#"<string name="at">\@home</string>"#));
    }

    #[test]
    fn po_uses_language_rules() {
        let text = to_po(&flat(json!({ "a_one": "1", "a_few": "2", "a_many": "5" })), "uk-UA");
        assert!(text.contains("\"Language: uk_UA\\n\""));
        assert!(text.contains("msgstr[2] \"5\""));
    }
}
