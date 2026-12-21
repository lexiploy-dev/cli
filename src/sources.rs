//! Project files in formats other than i18next JSON: YAML and XLIFF.
//!
//! Lexiploy stores i18next keys on the server. These files are converted on the way in (`push`)
//! and written back in the same format on the way out (`pull`), so a project can keep its
//! strings in YAML (Rails style, optionally wrapped in the locale) or XLIFF 1.2 / 2.0.
//! The format follows the extension in the `files` pattern of lexiploy.yml.

use std::sync::LazyLock;

use regex_lite::Regex;
use serde_json::{Map, Value};
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Json,
    Yaml,
    Xliff,
}

/// The extension that follows `{namespace}` in the pattern, for example `.json`.
pub fn suffix(pattern: &str) -> &str {
    pattern.rsplit("{namespace}").next().unwrap_or(".json")
}

pub fn kind(pattern: &str) -> Result<Kind, String> {
    let ext = suffix(pattern).to_ascii_lowercase();
    if ext.ends_with(".json") {
        Ok(Kind::Json)
    } else if ext.ends_with(".yml") || ext.ends_with(".yaml") {
        Ok(Kind::Yaml)
    } else if ext.ends_with(".xlf") || ext.ends_with(".xliff") {
        Ok(Kind::Xliff)
    } else {
        Err(format!(
            "files: unsupported extension in {pattern}. Use .json, .yml, .yaml, .xlf or .xliff"
        ))
    }
}

// ---------------------------------------------------------------- YAML

/// A YAML file as a nested object. `wrapped` is true when the whole file sits under one key
/// named after the locale (`en:` in Rails), which is removed here and put back on write.
pub struct YamlDoc {
    pub map: Map<String, Value>,
    pub wrapped: bool,
}

fn yaml_key(key: &Yaml) -> Option<String> {
    match key {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(n) => Some(n.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        Yaml::Null => Some("null".into()),
        _ => None,
    }
}

fn yaml_value(value: &Yaml) -> Option<Value> {
    match value {
        Yaml::String(s) | Yaml::Real(s) => Some(Value::String(s.clone())),
        Yaml::Integer(n) => Some(Value::String(n.to_string())),
        Yaml::Boolean(b) => Some(Value::String(b.to_string())),
        Yaml::Array(items) => Some(Value::Array(items.iter().filter_map(yaml_value).collect())),
        Yaml::Hash(hash) => {
            let mut map = Map::new();
            for (k, v) in hash {
                if let (Some(k), Some(v)) = (yaml_key(k), yaml_value(v)) {
                    map.insert(k, v);
                }
            }
            Some(Value::Object(map))
        }
        // Empty values and aliases carry no text.
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => None,
    }
}

pub fn read_yaml(text: &str, locale: &str) -> Result<YamlDoc, String> {
    let docs = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    let map = match docs.first().and_then(yaml_value) {
        Some(Value::Object(map)) => map,
        None => Map::new(),
        Some(_) => return Err("the file must hold a mapping of keys to strings".into()),
    };
    let same = |k: &str| k.eq_ignore_ascii_case(locale) || k.replace('_', "-").eq_ignore_ascii_case(locale);
    if map.len() == 1 {
        if let Some((key, Value::Object(inner))) = map.iter().next() {
            if same(key) {
                return Ok(YamlDoc {
                    map: inner.clone(),
                    wrapped: true,
                });
            }
        }
    }
    Ok(YamlDoc { map, wrapped: false })
}

const YAML_WORDS: [&str; 12] = [
    "true", "false", "yes", "no", "on", "off", "null", "y", "n", "~", "", "<<",
];

/// Whether a scalar can be written without quotes and read back as the same string.
fn yaml_plain(text: &str) -> bool {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[-+]?(\.?[0-9][0-9_.,eE+-]*|0x[0-9a-fA-F]+|0o[0-7]+|\.inf|\.nan)$").unwrap());
    if YAML_WORDS.contains(&text.to_ascii_lowercase().as_str()) || NUMBER.is_match(&text.to_ascii_lowercase()) {
        return false;
    }
    let first = text.chars().next().unwrap_or(' ');
    let last = text.chars().last().unwrap_or(' ');
    if first.is_whitespace() || last.is_whitespace() || "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        return false;
    }
    // Braces are valid in plain scalars, but interpolations ({{name}}, %{name}) are quoted by convention.
    !(text.contains(": ")
        || text.contains(" #")
        || text.ends_with(':')
        || text.contains(['{', '}'])
        || text.chars().any(|c| c.is_control()))
}

fn yaml_quote(text: &str) -> String {
    if yaml_plain(text) {
        return text.to_string();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn yaml_scalar(value: &Value) -> String {
    match value {
        Value::String(s) => yaml_quote(s),
        Value::Null => "\"\"".into(),
        other => yaml_quote(&other.to_string()),
    }
}

fn write_yaml_map(map: &Map<String, Value>, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    for (key, value) in map {
        let key = yaml_quote(key);
        match value {
            Value::Object(child) if child.is_empty() => out.push_str(&format!("{pad}{key}: {{}}\n")),
            Value::Object(child) => {
                out.push_str(&format!("{pad}{key}:\n"));
                write_yaml_map(child, indent + 2, out);
            }
            Value::Array(items) if items.is_empty() => out.push_str(&format!("{pad}{key}: []\n")),
            Value::Array(items) => {
                out.push_str(&format!("{pad}{key}:\n"));
                for item in items {
                    out.push_str(&format!("{pad}  - {}\n", yaml_scalar(item)));
                }
            }
            scalar => out.push_str(&format!("{pad}{key}: {}\n", yaml_scalar(scalar))),
        }
    }
}

pub fn write_yaml(map: &Map<String, Value>, locale: &str, wrapped: bool) -> String {
    let mut out = String::new();
    if wrapped {
        out.push_str(&format!("{}:\n", yaml_quote(locale)));
        write_yaml_map(map, 2, &mut out);
    } else if map.is_empty() {
        out.push_str("{}\n");
    } else {
        write_yaml_map(map, 0, &mut out);
    }
    out
}

// ---------------------------------------------------------------- XLIFF

/// One translation unit: its id, source text and target text if there is one.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub id: String,
    pub source: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XliffVersion {
    V1,
    V2,
}

pub struct XliffDoc {
    pub version: XliffVersion,
    pub units: Vec<Unit>,
}

/// Inline elements of XLIFF 1.2 and 2.0 that may appear inside source and target text.
const INLINE: [&str; 14] = [
    "x", "g", "bx", "ex", "ph", "bpt", "ept", "it", "mrk", "sub", "pc", "sc", "ec", "sm",
];

fn unescape(text: &str) -> String {
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"&(#x[0-9a-fA-F]+|#[0-9]+|lt|gt|amp|quot|apos);").unwrap());
    ENTITY
        .replace_all(text, |c: &regex_lite::Captures| {
            let name = &c[1];
            match name {
                "lt" => "<".into(),
                "gt" => ">".into(),
                "amp" => "&".into(),
                "quot" => "\"".into(),
                "apos" => "'".into(),
                _ => {
                    let code = if let Some(hex) = name.strip_prefix("#x") {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        name[1..].parse().ok()
                    };
                    code.and_then(char::from_u32)
                        .map(String::from)
                        .unwrap_or_else(|| c[0].to_string())
                }
            }
        })
        .into_owned()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn escape_attr(text: &str) -> String {
    escape(text).replace('"', "&quot;")
}

/// Text content of a source or target element. Text only: entities decoded, CDATA unwrapped.
/// With inline markup (placeholders such as `<x id="0"/>`) the inner XML is kept as it is, so it
/// survives the round trip; it is written back unescaped.
fn element_text(inner: &str) -> String {
    static CDATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!\[CDATA\[(.*?)\]\]>").unwrap());
    if inner.contains("<![CDATA[") && !CDATA.replace_all(inner, "").contains('<') {
        let mut out = String::new();
        let mut rest = inner;
        while let Some(m) = CDATA.captures(rest) {
            let whole = m.get(0).unwrap();
            out.push_str(&unescape(&rest[..whole.start()]));
            out.push_str(&m[1]);
            rest = &rest[whole.end()..];
        }
        out.push_str(&unescape(rest));
        return out;
    }
    if inner.contains('<') {
        inner.to_string()
    } else {
        unescape(inner)
    }
}

/// Whether a stored string is inline XLIFF markup to write back as is, not text to escape.
fn is_markup(text: &str) -> bool {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</?([A-Za-z][\w:-]*)(\s[^<>]*)?/?>").unwrap());
    if !text.contains('<') {
        return false;
    }
    let tags: Vec<_> = TAG.captures_iter(text).collect();
    // Every `<` must open a known inline element.
    !tags.is_empty()
        && tags.len() == text.matches('<').count()
        && tags.iter().all(|t| {
            let name = t[1].rsplit(':').next().unwrap_or(&t[1]);
            INLINE.contains(&name)
        })
}

fn xliff_text(text: &str) -> String {
    if is_markup(text) {
        text.to_string()
    } else {
        escape(text)
    }
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?:^|\s){name}\s*=\s*(?:"([^"]*)"|'([^']*)')"#)).ok()?;
    let c = re.captures(attrs)?;
    Some(unescape(c.get(1).or(c.get(2))?.as_str()))
}

pub fn read_xliff(text: &str) -> Result<XliffDoc, String> {
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    static ROOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<xliff\b([^>]*)>").unwrap());
    static UNIT1: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<trans-unit\b([^>]*?)(?:/>|>(.*?)</trans-unit>)").unwrap());
    static UNIT2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<unit\b([^>]*?)(?:/>|>(.*?)</unit>)").unwrap());
    static SOURCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<source\b[^>]*?(?:/>|>(.*?)</source>)").unwrap());
    static TARGET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<target\b[^>]*?(?:/>|>(.*?)</target>)").unwrap());

    let text = COMMENT.replace_all(text, "");
    let root = ROOT.captures(&text).ok_or("not an XLIFF file: no <xliff> element")?;
    let version = match attr(&root[1], "version") {
        Some(v) if v.starts_with('2') => XliffVersion::V2,
        _ => XliffVersion::V1,
    };
    let unit_re = if version == XliffVersion::V2 { &UNIT2 } else { &UNIT1 };
    let mut units = Vec::new();
    for unit in unit_re.captures_iter(&text) {
        let attrs = &unit[1];
        let Some(id) = attr(attrs, "id")
            .or_else(|| attr(attrs, "resname"))
            .or_else(|| attr(attrs, "name"))
        else {
            continue;
        };
        let body = unit.get(2).map(|m| m.as_str()).unwrap_or("");
        // XLIFF 2.0 may split a unit into segments: join them in order.
        let join = |re: &Regex| -> Option<String> {
            let parts: Vec<String> = re
                .captures_iter(body)
                .map(|c| c.get(1).map(|m| element_text(m.as_str())).unwrap_or_default())
                .collect();
            (!parts.is_empty()).then(|| parts.concat())
        };
        units.push(Unit {
            id,
            source: join(&SOURCE).unwrap_or_default(),
            target: join(&TARGET),
        });
    }
    Ok(XliffDoc { version, units })
}

/// Keys and strings of one locale: the source text in the source language file, the targets
/// (where present) in the other languages.
pub fn xliff_strings(doc: &XliffDoc, is_source: bool) -> Map<String, Value> {
    let mut map = Map::new();
    for unit in &doc.units {
        let text = if is_source {
            Some(
                unit.target
                    .clone()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| unit.source.clone()),
            )
        } else {
            unit.target.clone().filter(|t| !t.is_empty())
        };
        if let Some(text) = text {
            map.insert(unit.id.clone(), Value::String(text));
        }
    }
    map
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Writes one XLIFF file. `order` is the key order (keys of the source language first, then any
/// others); `source` holds the source strings, `target` this locale's strings (None for the
/// source language file itself).
pub fn write_xliff(
    version: XliffVersion,
    namespace: &str,
    source_locale: &str,
    locale: &str,
    order: &[String],
    source: &Map<String, Value>,
    target: Option<&Map<String, Value>>,
) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let src_lang = escape_attr(source_locale);
    let ns = escape_attr(namespace);
    let trg = target.map(|_| escape_attr(locale));
    match version {
        XliffVersion::V1 => {
            out.push_str("<xliff version=\"1.2\" xmlns=\"urn:oasis:names:tc:xliff:document:1.2\">\n");
            let target_attr = trg
                .as_ref()
                .map(|t| format!(" target-language=\"{t}\""))
                .unwrap_or_default();
            out.push_str(&format!(
                "  <file source-language=\"{src_lang}\"{target_attr} datatype=\"plaintext\" original=\"{ns}\">\n    <body>\n"
            ));
            for key in order {
                out.push_str(&format!("      <trans-unit id=\"{}\">\n", escape_attr(key)));
                out.push_str(&format!(
                    "        <source>{}</source>\n",
                    xliff_text(&source.get(key).map(plain).unwrap_or_default())
                ));
                if let Some(value) = target.and_then(|t| t.get(key)) {
                    out.push_str(&format!("        <target>{}</target>\n", xliff_text(&plain(value))));
                }
                out.push_str("      </trans-unit>\n");
            }
            out.push_str("    </body>\n  </file>\n</xliff>\n");
        }
        XliffVersion::V2 => {
            let target_attr = trg.as_ref().map(|t| format!(" trgLang=\"{t}\"")).unwrap_or_default();
            out.push_str(&format!(
                "<xliff xmlns=\"urn:oasis:names:tc:xliff:document:2.0\" version=\"2.0\" srcLang=\"{src_lang}\"{target_attr}>\n  <file id=\"{ns}\">\n"
            ));
            for key in order {
                out.push_str(&format!("    <unit id=\"{}\">\n      <segment>\n", escape_attr(key)));
                out.push_str(&format!(
                    "        <source>{}</source>\n",
                    xliff_text(&source.get(key).map(plain).unwrap_or_default())
                ));
                if let Some(value) = target.and_then(|t| t.get(key)) {
                    out.push_str(&format!("        <target>{}</target>\n", xliff_text(&plain(value))));
                }
                out.push_str("      </segment>\n    </unit>\n");
            }
            out.push_str("  </file>\n</xliff>\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn kinds_from_pattern() {
        assert_eq!(kind("locales/{locale}/{namespace}.json").unwrap(), Kind::Json);
        assert_eq!(kind("config/locales/{locale}/{namespace}.yml").unwrap(), Kind::Yaml);
        assert_eq!(kind("i18n/{locale}/{namespace}.YAML").unwrap(), Kind::Yaml);
        assert_eq!(kind("i18n/{locale}/{namespace}.xlf").unwrap(), Kind::Xliff);
        assert_eq!(suffix("i18n/{locale}/{namespace}.xliff"), ".xliff");
        assert!(kind("i18n/{locale}/{namespace}.po").is_err());
    }

    #[test]
    fn yaml_rails_round_trip() {
        let text = "en:\n  nav:\n    home: Home\n    greeting: \"Hello, %{name}\"\n  items_one: \"{{count}} item\"\n  items_other: \"{{count}} items\"\n  'yes': Yes please\n  empty:\n";
        let doc = read_yaml(text, "en").unwrap();
        assert!(doc.wrapped);
        assert_eq!(doc.map["nav"]["greeting"], "Hello, %{name}");
        assert_eq!(doc.map["yes"], "Yes please");
        assert!(!doc.map.contains_key("empty"));
        let written = write_yaml(&doc.map, "en", true);
        let again = read_yaml(&written, "en").unwrap();
        assert_eq!(again.map, doc.map);
        assert!(written.starts_with("en:\n  nav:\n    home: Home\n"));
    }

    #[test]
    fn yaml_quotes_what_needs_it() {
        let map = obj(json!({
            "a": "plain text", "b": "yes", "c": "12", "d": "x: y", "e": "#tag", "f": "line\nbreak",
            "g": " pad", "h": "say \"hi\"", "i": "", "j": "{{count}}", "on": "key needs quotes"
        }));
        let written = write_yaml(&map, "en", false);
        assert!(written.contains("a: plain text\n"));
        assert!(written.contains("b: \"yes\"\n"));
        assert!(written.contains("f: \"line\\nbreak\"\n"));
        assert!(written.contains("\"on\": key needs quotes\n"));
        assert_eq!(read_yaml(&written, "en").unwrap().map, map);
    }

    #[test]
    fn yaml_not_wrapped_when_key_is_not_the_locale() {
        let doc = read_yaml("menu:\n  play: Play\n", "en").unwrap();
        assert!(!doc.wrapped);
        assert_eq!(doc.map["menu"]["play"], "Play");
        let doc = read_yaml("pt_BR:\n  ok: Certo\n", "pt-BR").unwrap();
        assert!(doc.wrapped);
        assert!(read_yaml("- a\n- b\n", "en").is_err());
    }

    #[test]
    fn xliff_1_2_round_trip() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2" xmlns="urn:oasis:names:tc:xliff:document:1.2">
  <file source-language="en" target-language="uk" datatype="plaintext" original="common">
    <body>
      <!-- a comment <trans-unit id="ghost"> -->
      <trans-unit id="nav.home"><source>Home &amp; away</source><target>Дім &amp; виїзд</target></trans-unit>
      <trans-unit id="count" resname="ignored"><source>You have <x id="0"/> items</source><target>У вас <x id="0"/> речей</target></trans-unit>
      <trans-unit id="todo"><source>Not yet</source></trans-unit>
      <trans-unit id="cdata"><source><![CDATA[<b>Bold</b>]]></source><target state="translated"><![CDATA[<b>Жирно</b>]]></target></trans-unit>
    </body>
  </file>
</xliff>"#;
        let doc = read_xliff(text).unwrap();
        assert_eq!(doc.version, XliffVersion::V1);
        assert_eq!(doc.units.len(), 4);
        let uk = xliff_strings(&doc, false);
        assert_eq!(uk["nav.home"], "Дім & виїзд");
        assert_eq!(uk["count"], "У вас <x id=\"0\"/> речей");
        assert_eq!(uk["cdata"], "<b>Жирно</b>");
        assert!(!uk.contains_key("todo"));
        let en = xliff_strings(&doc, true);
        assert_eq!(en["todo"], "Not yet");

        let source = obj(
            json!({"nav.home": "Home & away", "count": "You have <x id=\"0\"/> items", "todo": "Not yet", "cdata": "<b>Bold</b>"}),
        );
        let order: Vec<String> = source.keys().cloned().collect();
        let written = write_xliff(XliffVersion::V1, "common", "en", "uk", &order, &source, Some(&uk));
        assert!(written.contains("<source>Home &amp; away</source>"));
        assert!(written.contains("<target>У вас <x id=\"0\"/> речей</target>"));
        assert!(written.contains("<target>&lt;b&gt;Жирно&lt;/b&gt;</target>"));
        assert!(written.contains("target-language=\"uk\""));
        let back = read_xliff(&written).unwrap();
        assert_eq!(xliff_strings(&back, false), uk);
        assert_eq!(xliff_strings(&back, true)["todo"], "Not yet");
    }

    #[test]
    fn xliff_2_0_round_trip() {
        let text = r#"<xliff xmlns="urn:oasis:names:tc:xliff:document:2.0" version="2.0" srcLang="en" trgLang="de">
  <file id="f1">
    <unit id="menu.play"><segment><source>Play</source><target>Spielen</target></segment></unit>
    <unit id="two"><segment><source>One. </source><target>Eins. </target></segment><segment><source>Two.</source><target>Zwei.</target></segment></unit>
    <unit id='single'><segment><source>Hi</source></segment></unit>
  </file>
</xliff>"#;
        let doc = read_xliff(text).unwrap();
        assert_eq!(doc.version, XliffVersion::V2);
        let de = xliff_strings(&doc, false);
        assert_eq!(de["menu.play"], "Spielen");
        assert_eq!(de["two"], "Eins. Zwei.");
        assert!(!de.contains_key("single"));
        let source = xliff_strings(&doc, true);
        let order: Vec<String> = doc.units.iter().map(|u| u.id.clone()).collect();
        let written = write_xliff(XliffVersion::V2, "common", "en", "de", &order, &source, Some(&de));
        assert!(written.contains("version=\"2.0\" srcLang=\"en\" trgLang=\"de\""));
        assert_eq!(xliff_strings(&read_xliff(&written).unwrap(), false), de);
    }

    #[test]
    fn markup_detection() {
        assert!(is_markup("Hi <x id=\"1\"/>"));
        assert!(is_markup("<g id=\"1\">bold</g> text"));
        assert!(!is_markup("a < b"));
        assert!(!is_markup("<b>html</b>"));
        assert!(read_xliff("<html/>").is_err());
    }
}
