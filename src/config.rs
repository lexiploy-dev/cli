//! lexiploy.yml: a small, fixed subset of YAML, read without a YAML library.

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub project: String,
    pub format: String,
    pub source_locale: String,
    pub files: String,
    pub pull_env: String,
    pub pull_locales: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            project: String::new(),
            format: "i18next".into(),
            source_locale: "en".into(),
            files: "locales/{locale}/{namespace}.json".into(),
            pull_env: "production".into(),
            pull_locales: Vec::new(),
        }
    }
}

fn unquote(value: &str) -> String {
    let value = value.strip_prefix(['\'', '"']).unwrap_or(value);
    value.strip_suffix(['\'', '"']).unwrap_or(value).to_string()
}

fn is_key(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A name that is safe as one URL path segment: letters, digits, `-`, `_`, `.`, but not `.` or `..`.
pub fn is_slug(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut config = Config::default();
    let mut in_pull = false;
    let mut locales_list = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indented = line.starts_with(char::is_whitespace);
        if in_pull && locales_list && indented {
            if let Some(item) = trimmed.strip_prefix('-') {
                let item = item.trim();
                if !item.is_empty() {
                    config.pull_locales.push(unquote(item));
                    continue;
                }
            }
        }
        locales_list = false;
        if line.starts_with("pull:") {
            in_pull = true;
            continue;
        }
        if !indented {
            in_pull = false;
        }
        let Some((key, raw)) = trimmed.split_once(':') else {
            continue;
        };
        if !is_key(key) {
            continue;
        }
        let raw = raw.trim();
        let raw = raw.strip_prefix('[').unwrap_or(raw);
        let value = unquote(raw.strip_suffix(']').unwrap_or(raw));
        match (in_pull, key) {
            (true, "env") => config.pull_env = value,
            (true, "locales") => {
                config.pull_locales = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                locales_list = value.is_empty();
            }
            (_, "project") => config.project = value,
            (_, "format") => config.format = value,
            (_, "source_locale") => config.source_locale = value,
            (_, "files") => config.files = value,
            _ => {}
        }
    }
    if config.project.is_empty() {
        return Err("lexiploy.yml has no project".into());
    }
    if !is_slug(&config.project) {
        return Err(format!(
            "project in lexiploy.yml must be a slug (letters, digits, -, _, .): {}",
            config.project
        ));
    }
    Ok(config)
}

pub fn render(project: &str, source: &str, files: &str, locales: &[String]) -> String {
    format!(
        "project: {project}\nformat: i18next\nsource_locale: {source}\nfiles: {files}\npull:\n  env: production\n  locales: [{}]\n",
        locales.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_inline_and_block_lists() {
        let inline = parse("project: shop\nsource_locale: 'en'\nfiles: \"i18n/{locale}/{namespace}.json\"\npull:\n  env: staging\n  locales: [en, uk]\n").unwrap();
        assert_eq!(inline.project, "shop");
        assert_eq!(inline.files, "i18n/{locale}/{namespace}.json");
        assert_eq!(inline.pull_env, "staging");
        assert_eq!(inline.pull_locales, ["en", "uk"]);

        let block = parse(
            "# comment\r\nproject: shop\r\npull:\r\n  locales:\r\n    - en\r\n    - \"de\"\r\nformat: i18next\r\n",
        )
        .unwrap();
        assert_eq!(block.pull_locales, ["en", "de"]);
        assert_eq!(block.pull_env, "production");
    }

    #[test]
    fn requires_project_and_round_trips_init() {
        assert!(parse("format: i18next\n").is_err());
        assert!(parse("project: ../admin\n").is_err());
        assert!(parse("project: a/b\n").is_err());
        let text = render(
            "shop",
            "en",
            "locales/{locale}/{namespace}.json",
            &["en".into(), "uk".into()],
        );
        let config = parse(&text).unwrap();
        assert_eq!(config.pull_locales, ["en", "uk"]);
        assert_eq!(config.source_locale, "en");
    }
}
