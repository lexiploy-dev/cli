//! The commands: init, push, pull, validate, publish, promote, rollback, types, translate, version.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::VERSION;
use crate::api::Client;
use crate::arrange::{arrange_like, flatten_paths};
use crate::config::{self, Config};
use crate::formats::{FORMATS, write_format};
use crate::json::pretty;
use crate::sources::{self, Kind, XliffVersion};

const CONFIG_FILE: &str = "lexiploy.yml";

/// Where command output goes: the terminal, or buffers when the MCP server runs a command.
pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

macro_rules! say {
    ($io:expr, $($arg:tt)*) => {{
        let _ = writeln!($io.out, $($arg)*);
    }};
}

macro_rules! warn {
    ($io:expr, $($arg:tt)*) => {{
        let _ = writeln!($io.err, $($arg)*);
    }};
}

pub const USAGE: &str = "Usage: lexiploy <command> [options]

Commands:
  init --project <slug> [--source en] [--locales en,uk] [--files <pattern>]
                      (pattern ends in .json, .yml/.yaml or .xlf/.xliff)
  push [--with-translations] [--prune]
  pull [--env production] [--force] [--to android|ios|arb|po --out <dir>]
  validate
  publish [--note <text>]
  promote --to <env> (--version <n> | --from <env>)
  rollback --env <env>
  types [--out src/i18n.d.ts]
  translate --locales de,uk [--missing] [--yes]
  mcp                 (Model Context Protocol server on stdio, for AI agents)
  version

Environment: LEXIPLOY_TOKEN (required), LEXIPLOY_API (default https://lexiploy.com/api/v1).
Guide: https://lexiploy.com/integrate.md";

struct Args<'a> {
    items: &'a [String],
}

impl Args<'_> {
    /// The value after `name`, if the flag is present and followed by a value.
    fn value(&self, name: &str) -> Option<String> {
        let index = self.items.iter().position(|a| a == name)?;
        self.items.get(index + 1).filter(|v| !v.starts_with("--")).cloned()
    }

    fn value_or(&self, name: &str, fallback: &str) -> String {
        self.value(name)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    }

    fn flag(&self, name: &str) -> bool {
        self.items.iter().any(|a| a == name)
    }
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn read_config() -> Result<Config, String> {
    let text = fs::read_to_string(CONFIG_FILE).map_err(|_| format!("{CONFIG_FILE} not found. Run lexiploy init."))?;
    config::parse(&text)
}

/// Reads a JSON file that holds an object; anything else counts as absent.
fn read_json_object(path: &Path) -> Option<Map<String, Value>> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

fn file_path(pattern: &str, locale: &str, namespace: &str) -> String {
    pattern
        .replacen("{locale}", locale, 1)
        .replacen("{namespace}", namespace, 1)
}

fn show(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "0".into(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Output paths may come from an AI agent (`out`) or from a cloned repository (`files`), so they must
/// stay inside the project folder: no absolute paths, drive letters or `..`, with either separator.
fn inside_project(option: &str, value: &str) -> Result<(), String> {
    // A colon anywhere: "{locale}:x" becomes a drive path on Windows once the locale is filled in.
    if value.contains(':') || value.starts_with(['/', '\\']) || value.split(['/', '\\']).any(|part| part == "..") {
        return Err(format!(
            "{option} must be a relative path inside the project folder, without \"..\": {value}. \
             To write elsewhere, run lexiploy from a parent folder that holds {CONFIG_FILE}."
        ));
    }
    Ok(())
}

/// Refuses a path that leaves the project folder through a symbolic link, dangling ones included.
fn no_link_outside(path: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let root = Path::new(".").canonicalize().map_err(fail)?;
    // The deepest part of the path that exists decides where the rest would be created.
    for part in root.join(path).ancestors() {
        if fs::symlink_metadata(part).is_err() {
            continue;
        }
        return match part.canonicalize() {
            Ok(real) if real.starts_with(&root) => Ok(()),
            _ => Err(format!(
                "{}: a symbolic link leads outside the project folder",
                path.display()
            )),
        };
    }
    Ok(())
}

/// The only place that writes files: creates the folders and writes `text` inside the project.
pub(crate) fn write_text(path: &Path, text: &str) -> Result<(), String> {
    no_link_outside(path)?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs a command with output on the terminal.
pub fn run(argv: &[String]) -> Result<(), String> {
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();
    run_with(
        argv,
        &mut Io {
            out: &mut stdout,
            err: &mut stderr,
        },
    )
}

/// Runs a command with output to the given writers.
pub fn run_with(argv: &[String], io: &mut Io) -> Result<(), String> {
    let Some((command, rest)) = argv.split_first() else {
        say!(io, "{USAGE}");
        return Ok(());
    };
    let args = Args { items: rest };
    match command.as_str() {
        "--version" | "-V" | "version" => {
            say!(io, "{VERSION}");
            Ok(())
        }
        "--help" | "-h" | "help" => {
            say!(io, "{USAGE}");
            Ok(())
        }
        "init" => init(io, &args),
        "mcp" => crate::mcp::serve(),
        "push" | "pull" | "validate" | "publish" | "promote" | "rollback" | "types" | "translate" => {
            let config = read_config()?;
            let client = Client::from_env()?;
            match command.as_str() {
                "push" => push(io, &config, &client, &args),
                "pull" => pull(io, &config, &client, &args),
                "validate" => validate(io, &config, &client),
                "publish" => publish(io, &config, &client, &args),
                "promote" => promote(io, &config, &client, &args),
                "rollback" => rollback(io, &config, &client, &args),
                "types" => types(io, &config, &client, &args),
                _ => translate(io, &config, &client, &args),
            }
        }
        other => Err(format!("Unknown command: {other}\n\n{USAGE}")),
    }
}

fn init(io: &mut Io, args: &Args) -> Result<(), String> {
    if Path::new(CONFIG_FILE).exists() {
        return Err(format!("{CONFIG_FILE} already exists"));
    }
    let project = args
        .value("--project")
        .filter(|p| !p.is_empty())
        .ok_or("--project <slug> is required, for example: lexiploy init --project shop --source en --locales en,uk")?;
    if !config::is_slug(&project) {
        return Err(format!(
            "--project must be a slug (letters, digits, -, _, .): {project}"
        ));
    }
    let source = args.value_or("--source", "en");
    let files = args.value_or("--files", "locales/{locale}/{namespace}.json");
    inside_project("--files", &files)?;
    let mut locales = list(&args.value_or("--locales", &source));
    if !locales.contains(&source) {
        locales.insert(0, source.clone());
    }
    // Each value becomes one line of lexiploy.yml; a line break would add keys of its own.
    if [&source, &files]
        .into_iter()
        .chain(locales.iter())
        .any(|v| v.contains(['\n', '\r']))
    {
        return Err("Values for lexiploy.yml must not contain line breaks".into());
    }
    write_text(
        Path::new(CONFIG_FILE),
        &config::render(&project, &source, &files, &locales),
    )?;
    say!(io, "Created {CONFIG_FILE}");
    Ok(())
}

fn push(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let with_translations = args.flag("--with-translations");
    let prune = args.flag("--prune");
    inside_project(&format!("files in {CONFIG_FILE}"), &config.files)?;
    let kind = sources::kind(&config.files)?;
    let suffix = sources::suffix(&config.files).to_string();
    if !config.files.contains("{locale}/") {
        return Err("The files pattern must contain {locale}/, for example locales/{locale}/{namespace}.json".into());
    }
    let root = config
        .files
        .split("{locale}")
        .next()
        .filter(|r| !r.is_empty())
        .unwrap_or(".");
    let mut locales: Vec<String> = fs::read_dir(root)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    if !locales.contains(&config.source_locale) {
        return Err(format!(
            "No folder for the source language: {}",
            file_path(&config.files, &config.source_locale, "")
        ));
    }
    // Source first: it creates the keys and their source strings, translations attach to them.
    let source = &config.source_locale;
    locales.sort_by(|x, y| (x != source).cmp(&(y != source)).then_with(|| x.cmp(y)));
    for locale in &locales {
        if !with_translations && locale != source {
            continue;
        }
        let sample = PathBuf::from(file_path(&config.files, locale, "placeholder"));
        let dir = sample
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let mut files: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                name.len() > suffix.len() && name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase())
            })
            .collect();
        files.sort();
        for file in files {
            let namespace = &file[..file.len() - suffix.len()];
            let path = dir.join(&file);
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let document =
                read_document(kind, &text, locale, locale == source).map_err(|e| format!("{}: {e}", path.display()))?;
            let result = client.post(
                &format!("/projects/{}/import", config.project),
                &json!({ "locale": locale, "namespace": namespace, "document": document, "with_translations": with_translations, "prune": prune }),
                false,
            )?;
            let mut line = format!(
                "{locale}/{namespace}: keys +{}, new strings {}, changed {}, unchanged {}",
                show(result.get("created")),
                show(result.get("inserted")),
                show(result.get("updated")),
                show(result.get("unchanged")),
            );
            if truthy(result.get("skipped_edited")) {
                line.push_str(&format!(
                    ", skipped editor changes {}",
                    show(result.get("skipped_edited"))
                ));
            }
            if truthy(result.get("archived")) {
                line.push_str(&format!(", archived {}", show(result.get("archived"))));
            }
            say!(io, "{line}");
        }
    }
    Ok(())
}

fn safe_segment(value: &str) -> bool {
    config::is_slug(value)
}

/// Splits "uk/common.json" into ("uk", "common"). Names from the server that could leave the
/// target folder (`..`, separators, drive letters) are rejected.
fn split_name(name: &str) -> Option<(&str, &str)> {
    let (locale, file) = name.split_once('/')?;
    let namespace = file.strip_suffix(".json").unwrap_or(file);
    (safe_segment(locale) && safe_segment(namespace)).then_some((locale, namespace))
}

fn pull(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let env = args.value_or(
        "--env",
        if config.pull_env.is_empty() {
            "production"
        } else {
            &config.pull_env
        },
    );
    let force = args.flag("--force");
    if let Some(out) = args.value("--out") {
        inside_project("--out", &out)?;
    }
    let data = client.get(&format!("/projects/{}/export?env={}", config.project, encode(&env)))?;
    let empty = Map::new();
    let files = data.get("files").and_then(Value::as_object).unwrap_or(&empty);
    let wanted = |locale: &str| config.pull_locales.is_empty() || config.pull_locales.iter().any(|l| l == locale);

    if let Some(to) = args.value("--to") {
        // Native formats are generated output: written to --out, never read back by push.
        if !FORMATS.contains(&to.as_str()) {
            return Err(format!("--to: {}", FORMATS.join(", ")));
        }
        let out = args
            .value("--out")
            .ok_or("--out <folder> is required, for example --out app/src/main/res")?;
        for (name, document) in files {
            let Some((locale, namespace)) = split_name(name) else {
                warn!(io, "Skipped {name}: not a valid locale/namespace name");
                continue;
            };
            if !wanted(locale) {
                continue;
            }
            let flat = document.as_object().unwrap_or(&empty);
            for path in write_format(&to, Path::new(&out), locale, namespace, flat, &config.source_locale)? {
                say!(io, "{}", path.display());
            }
        }
        return Ok(());
    }

    inside_project(&format!("files in {CONFIG_FILE}"), &config.files)?;
    let kind = sources::kind(&config.files)?;
    let mut held = 0;
    for (name, document) in files {
        let Some((locale, namespace)) = split_name(name) else {
            warn!(io, "Skipped {name}: not a valid locale/namespace name");
            continue;
        };
        if !wanted(locale) {
            continue;
        }
        let document = document.as_object().unwrap_or(&empty);
        let path = PathBuf::from(file_path(&config.files, locale, namespace));
        if kind != Kind::Json {
            let source_doc = files
                .get(&format!("{}/{namespace}.json", config.source_locale))
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            match write_other(kind, config, &path, locale, namespace, document, source_doc, force)? {
                Some(lost) => {
                    held += 1;
                    warn!(
                        io,
                        "{}: skipped, {} keys exist locally but not in {env} (for example {}).",
                        path.display(),
                        lost.len(),
                        lost.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                    );
                }
                None => say!(io, "{}", path.display()),
            }
            continue;
        }
        // Keep the order (and nesting) of the file already on disk, or of the source file,
        // so a pull right after a push changes no lines.
        let local = read_json_object(&path);
        let template = local
            .clone()
            .or_else(|| read_json_object(Path::new(&file_path(&config.files, &config.source_locale, namespace))));
        // Keys on disk that the environment lacks are usually unpublished work: do not wipe them silently.
        let lost: Vec<String> = local
            .as_ref()
            .map(|l| {
                flatten_paths(l)
                    .into_iter()
                    .filter(|k| !document.contains_key(k))
                    .collect()
            })
            .unwrap_or_default();
        if !lost.is_empty() && !force {
            held += 1;
            warn!(
                io,
                "{}: skipped, {} keys exist locally but not in {env} (for example {}).",
                path.display(),
                lost.len(),
                lost.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
            );
            continue;
        }
        let arranged = arrange_like(document, template.as_ref());
        write_text(&path, &format!("{}\n", pretty(&Value::Object(arranged))))?;
        say!(io, "{}", path.display());
    }
    if held > 0 {
        return Err(format!(
            "Files not written: {held}. Push and publish/promote first, or run pull --force to delete these keys locally."
        ));
    }
    Ok(())
}

/// The strings of one project file as the JSON document the server imports.
fn read_document(kind: Kind, text: &str, locale: &str, is_source: bool) -> Result<Value, String> {
    match kind {
        Kind::Json => serde_json::from_str(text).map_err(|e| e.to_string()),
        Kind::Yaml => Ok(Value::Object(sources::read_yaml(text, locale)?.map)),
        Kind::Xliff => Ok(Value::Object(sources::xliff_strings(
            &sources::read_xliff(text)?,
            is_source,
        ))),
    }
}

/// Writes a pulled YAML or XLIFF file, keeping the layout of the file already on disk.
/// Returns the keys that would be lost (and writes nothing) unless `force` is set.
#[allow(clippy::too_many_arguments)]
fn write_other(
    kind: Kind,
    config: &Config,
    path: &Path,
    locale: &str,
    namespace: &str,
    document: &Map<String, Value>,
    source_doc: &Map<String, Value>,
    force: bool,
) -> Result<Option<Vec<String>>, String> {
    let is_source = locale == config.source_locale;
    let local_text = fs::read_to_string(path).ok();
    let source_path = file_path(&config.files, &config.source_locale, namespace);
    let lost = |local: &Map<String, Value>| -> Vec<String> {
        flatten_paths(local)
            .into_iter()
            .filter(|k| !document.contains_key(k))
            .collect()
    };
    match kind {
        Kind::Json => unreachable!("JSON files are written by pull itself"),
        Kind::Yaml => {
            let local = local_text.as_deref().and_then(|t| sources::read_yaml(t, locale).ok());
            let source_file = fs::read_to_string(&source_path)
                .ok()
                .and_then(|t| sources::read_yaml(&t, &config.source_locale).ok());
            if let Some(local) = &local {
                let missing = lost(&local.map);
                if !missing.is_empty() && !force {
                    return Ok(Some(missing));
                }
            }
            let wrapped = local
                .as_ref()
                .or(source_file.as_ref())
                .map(|d| d.wrapped)
                .unwrap_or(false);
            let template = local.as_ref().or(source_file.as_ref()).map(|d| &d.map);
            let arranged = arrange_like(document, template);
            write_text(path, &sources::write_yaml(&arranged, locale, wrapped))?;
        }
        Kind::Xliff => {
            let local = local_text.as_deref().and_then(|t| sources::read_xliff(t).ok());
            let source_file = fs::read_to_string(&source_path)
                .ok()
                .and_then(|t| sources::read_xliff(&t).ok());
            if let Some(local) = &local {
                let missing = lost(&sources::xliff_strings(local, is_source));
                if !missing.is_empty() && !force {
                    return Ok(Some(missing));
                }
            }
            let layout = local.as_ref().or(source_file.as_ref());
            let version = layout.map(|d| d.version).unwrap_or(XliffVersion::V1);
            // Key order: the file on disk, then new source keys, then anything else.
            let mut order: Vec<String> = layout
                .map(|d| d.units.iter().map(|u| u.id.clone()).collect())
                .unwrap_or_default();
            order.retain(|k| source_doc.contains_key(k) || document.contains_key(k));
            for key in source_doc.keys().chain(document.keys()) {
                if !order.contains(key) {
                    order.push(key.clone());
                }
            }
            let (source, target) = if is_source {
                (document, None)
            } else {
                (source_doc, Some(document))
            };
            write_text(
                path,
                &sources::write_xliff(
                    version,
                    namespace,
                    &config.source_locale,
                    locale,
                    &order,
                    source,
                    target,
                ),
            )?;
        }
    }
    Ok(None)
}

fn validate(io: &mut Io, config: &Config, client: &Client) -> Result<(), String> {
    let result = client.post(&format!("/projects/{}/validate", config.project), &json!({}), false)?;
    let text = |v: &Value, k: &str| show(v.get(k));
    for warning in result.get("warnings").and_then(Value::as_array).into_iter().flatten() {
        warn!(
            io,
            "! {}:{} {}: {}",
            text(warning, "namespace"),
            text(warning, "key"),
            text(warning, "locale"),
            text(warning, "message")
        );
    }
    if !truthy(result.get("ok")) {
        warn!(io, "{}", text(&result, "message"));
        for issue in result.get("issues").and_then(Value::as_array).into_iter().flatten() {
            warn!(
                io,
                "- {} {}: {}",
                text(issue, "key"),
                text(issue, "locale"),
                text(issue, "type")
            );
        }
        return Err(String::new());
    }
    say!(io, "No variable errors");
    Ok(())
}

fn publish(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let note = args.value("--note").filter(|n| !n.is_empty());
    let result = client.post(
        &format!("/projects/{}/versions", config.project),
        &json!({ "note": note }),
        true,
    )?;
    let environment = result
        .get("environment")
        .filter(|e| truthy(Some(e)))
        .map(|e| show(Some(e)));
    say!(
        io,
        "v{} → {}",
        show(result.get("version")),
        environment.unwrap_or_else(|| "not deployed".into())
    );
    Ok(())
}

fn promote(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let env = args.value("--to").unwrap_or_default();
    let mut version = args.value("--version").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    if version == 0 {
        if let Some(from) = args.value("--from") {
            // --from staging: promote whatever version that environment serves now.
            let project = client.get(&format!("/projects/{}", config.project))?;
            version = project
                .get("environments")
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .find(|e| e.get("name").and_then(Value::as_str) == Some(from.as_str()))
                })
                .and_then(|e| e.get("version"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if version == 0 {
                return Err(format!("Environment {from} has no version"));
            }
        }
    }
    if env.is_empty() || version == 0 {
        return Err("--to and --version <n> (or --from <environment>) are required".into());
    }
    if !safe_segment(&env) {
        return Err(format!("Invalid environment name: {env}"));
    }
    let result = client.post(
        &format!("/projects/{}/environments/{env}/promote", config.project),
        &json!({ "version": version }),
        true,
    )?;
    say!(io, "{env} → v{}", show(result.get("version")));
    Ok(())
}

fn rollback(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let env = args
        .value("--env")
        .filter(|e| !e.is_empty())
        .ok_or("--env is required")?;
    if !safe_segment(&env) {
        return Err(format!("Invalid environment name: {env}"));
    }
    let result = client.post(
        &format!("/projects/{}/environments/{env}/rollback", config.project),
        &json!({}),
        true,
    )?;
    say!(io, "{env} → v{}", show(result.get("version")));
    Ok(())
}

fn types(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let out = args.value_or("--out", "src/i18n.d.ts");
    inside_project("--out", &out)?;
    if !out.ends_with(".ts") {
        return Err(format!("--out must be a .ts or .d.ts file: {out}"));
    }
    let mut names: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut path = format!("/projects/{}/keys?limit=200", config.project);
        if let Some(c) = &cursor {
            path.push_str(&format!("&cursor={}", encode(c)));
        }
        let data = client.get(&path)?;
        for key in data.get("keys").and_then(Value::as_array).into_iter().flatten() {
            if let Some(name) = key.get("name").and_then(Value::as_str) {
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
        cursor = data
            .get("next_cursor")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    let union = if names.is_empty() {
        "string".to_string()
    } else {
        names
            .iter()
            .map(|n| Value::String(n.clone()).to_string())
            .collect::<Vec<_>>()
            .join(" | ")
    };
    write_text(Path::new(&out), &format!("export type TranslationKeys = {union};\n"))?;
    say!(io, "{out}");
    Ok(())
}

fn translate(io: &mut Io, config: &Config, client: &Client, args: &Args) -> Result<(), String> {
    let locales = list(&args.value("--locales").unwrap_or_default());
    let scope = if args.flag("--missing") { "missing" } else { "stale" };
    if locales.is_empty() {
        return Err("--locales is required, for example --locales de,uk".into());
    }
    let body = json!({ "locales": locales, "scope": scope, "quality": "fast" });
    let estimate = client.post(&format!("/projects/{}/ai/estimate", config.project), &body, false)?;
    say!(
        io,
        "dry run: {} credits, {} keys",
        show(estimate.get("credits")),
        show(estimate.get("keys_total"))
    );
    if !args.flag("--yes") {
        say!(io, "Run again with --yes to spend the credits and write drafts.");
        return Ok(());
    }
    let result = client.post(&format!("/projects/{}/ai/jobs", config.project), &body, true)?;
    let job = result.get("job").cloned().unwrap_or(Value::Null);
    say!(
        io,
        "{}: charged {}",
        show(job.get("status")),
        show(job.get("credits_charged"))
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(split_name("pt-BR/common.json"), Some(("pt-BR", "common")));
        assert_eq!(split_name("en/app.v2.json"), Some(("en", "app.v2")));
        for bad in [
            "../x.json",
            "en/../../etc.json",
            "en/a/b.json",
            "..\\x/a.json",
            "C:/a.json",
            "en/.json",
            "en",
        ] {
            assert_eq!(split_name(bad), None, "{bad}");
        }
        assert_eq!(
            file_path("locales/{locale}/{namespace}.json", "uk", "menu"),
            "locales/uk/menu.json"
        );
        assert_eq!(encode("pre prod/é"), "pre%20prod%2F%C3%A9");
        assert!(!safe_segment("../projects") && !safe_segment("prod/x") && safe_segment("pre-prod"));
        for good in [
            "src/i18n.d.ts",
            "./out",
            "app/src/main/res",
            "a..b/c",
            "locales/{locale}/{namespace}.json",
        ] {
            assert!(inside_project("--out", good).is_ok(), "{good}");
        }
        for bad in [
            "/tmp/x",
            "../x",
            "a/../../x",
            "a/..",
            "..\\x",
            "\\\\host\\x",
            "C:\\x",
            "C:x",
        ] {
            assert!(inside_project("--out", bad).is_err(), "{bad}");
        }
        let items = vec!["--note".to_string(), "--yes".to_string()];
        let args = Args { items: &items };
        assert_eq!(args.value("--note"), None);
        assert!(args.flag("--yes"));
    }
}
