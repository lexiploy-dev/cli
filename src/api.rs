//! HTTP client for the Lexiploy API. Token: LEXIPLOY_TOKEN; base URL: LEXIPLOY_API.

use std::time::Duration;

use serde_json::{Map, Value};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

const MAX_BODY: u64 = 256 * 1024 * 1024;

pub struct Client {
    agent: Agent,
    base: String,
    token: String,
}

fn agent() -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(format!("lexiploy-cli/{}", crate::VERSION))
        // The OS trust store, so corporate proxies with their own CA work.
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Builds the error line the JavaScript CLI printed: `POST /path: HTTP 400 · error · message · …`.
pub fn error_line(method: &str, path: &str, status: u16, data: &Value) -> String {
    let mut parts = vec![format!("HTTP {status}")];
    for field in ["error", "message"] {
        match data.get(field) {
            Some(Value::String(s)) if !s.is_empty() => parts.push(s.clone()),
            Some(Value::Null) | Some(Value::Bool(false)) | None => {}
            Some(Value::String(_)) => {}
            Some(other) => parts.push(other.to_string()),
        }
    }
    if let Some(Value::Array(issues)) = data.get("issues") {
        if !issues.is_empty() {
            parts.push(format!("{} issue(s)", issues.len()));
        }
    }
    if let Some(details) = data.get("details").filter(|d| !d.is_null()) {
        parts.push(details.to_string());
    }
    if let Some(Value::String(raw)) = data.get("raw") {
        if !raw.is_empty() {
            parts.push(raw.clone());
        }
    }
    format!("{method} {path}: {}", parts.join(" · "))
}

impl Client {
    pub fn from_env() -> Result<Client, String> {
        let token = std::env::var("LEXIPLOY_TOKEN").unwrap_or_default();
        if token.is_empty() {
            return Err(
                "Set LEXIPLOY_TOKEN (create one on the Integrations page of your project at https://lexiploy.com)"
                    .into(),
            );
        }
        let base = std::env::var("LEXIPLOY_API").ok().filter(|s| !s.is_empty());
        let base = base.unwrap_or_else(|| "https://lexiploy.com/api/v1".into());
        Ok(Client {
            agent: agent(),
            base: base.trim_end_matches('/').to_string(),
            token,
        })
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        self.send("GET", path, None, None)
    }

    pub fn post(&self, path: &str, body: &Value, idempotent: bool) -> Result<Value, String> {
        let key = idempotent.then(|| uuid::Uuid::new_v4().to_string());
        self.send("POST", path, Some(body), key.as_deref())
    }

    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        idempotency_key: Option<&str>,
    ) -> Result<Value, String> {
        let url = format!("{}{}", self.base, path);
        let auth = format!("Bearer {}", self.token);
        let fail = |e: ureq::Error| format!("{method} {path}: {e}");
        let mut response = match body {
            None => self
                .agent
                .get(&url)
                .header("authorization", &auth)
                .call()
                .map_err(fail)?,
            Some(body) => {
                let mut request = self
                    .agent
                    .post(&url)
                    .header("authorization", &auth)
                    .header("content-type", "application/json");
                if let Some(key) = idempotency_key {
                    request = request.header("idempotency-key", key);
                }
                request.send(body.to_string()).map_err(fail)?
            }
        };
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(fail)?;
        let data = if text.is_empty() {
            Value::Object(Map::new())
        } else {
            serde_json::from_str(&text).unwrap_or_else(|_| {
                let mut map = Map::new();
                map.insert("raw".into(), Value::String(text.chars().take(300).collect()));
                Value::Object(map)
            })
        };
        if !(200..300).contains(&status) {
            return Err(error_line(method, path, status, &data));
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn error_line_lists_server_details() {
        let data = json!({ "error": "invalid_placeholders", "message": "Fix variables", "issues": [1, 2] });
        assert_eq!(
            error_line("POST", "/projects/shop/versions", 422, &data),
            "POST /projects/shop/versions: HTTP 422 · invalid_placeholders · Fix variables · 2 issue(s)"
        );
        assert_eq!(
            error_line("GET", "/x", 502, &json!({ "raw": "Bad gateway" })),
            "GET /x: HTTP 502 · Bad gateway"
        );
    }
}
