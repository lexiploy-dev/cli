# Threat model: Lexiploy CLI

A Rust command line client (`lexiploy`) for the Lexiploy API. It reads translation files from the project
(i18next JSON, YAML, XLIFF), uploads them (`push`), downloads environments and writes files (`pull`, also as
Android/iOS/ARB/gettext with `--to`), writes TypeScript types (`types`), and runs an MCP server on stdio
(`mcp`) that maps tool calls to the same commands. It authenticates with `LEXIPLOY_TOKEN` (bearer header).

## In scope

- `src/api.rs`: HTTP client, TLS (rustls with the OS verifier), redirects, response size limit, error lines.
- `src/commands.rs`: argument parsing, building API paths, writing pulled files (`split_name`, `file_path`,
  `write_text`), `types`, `init`.
- `src/formats.rs`: generators for `strings.xml`, `.strings`/`.stringsdict`, `.arb`, `.po` (escaping).
- `src/sources.rs`: YAML and XLIFF readers and writers (escaping, inline markup).
- `src/arrange.rs`, `src/config.rs`: key ordering, `lexiploy.yml` parser and slug checks.
- `src/mcp.rs`: JSON-RPC handling and mapping of tool arguments to command lines.
- Install and release paths: `scripts/install.sh`, `scripts/install.ps1`, `npm/lexiploy/bin/lexiploy.js`,
  `.github/workflows/*.yml` (checksums, pinned actions, token permissions, script injection).

## Adversarial inputs

- **API responses** (`/export`, `/keys`, `/validate`, error bodies). Key names, file names (`<locale>/<ns>.json`)
  and string values come from the server and from anyone who can edit the project (translators, editors,
  AI translation). They must never make `pull`/`types` write outside the configured folder, never break out
  of the escaping of the generated file format, and never crash or hang the CLI.
- **MCP tool calls.** Arguments come from an AI agent that may be steered by prompt injection; they must map
  to CLI arguments without option injection and without touching anything beyond what the CLI command does.
- **Project files read by `push`** when they come from an untrusted pull request in CI.
- **Release assets** fetched by the install scripts (integrity checked against the published SHA-256).

## Trusted

- The user running the CLI: command line arguments, `lexiploy.yml`, environment variables (`LEXIPLOY_TOKEN`,
  `LEXIPLOY_API`, proxy settings), the working directory.
- The Lexiploy API's authentication and authorization (server side, not in this repository).
- GitHub Releases and the operating system trust store.

## Out of scope

- Server-side bugs of lexiploy.com.
- Attacks that need control of the user's environment variables or `lexiploy.yml`.
- Denial of service that needs gigabyte-sized local files.

## Severity rubric

- **Critical:** a server response or MCP call leads to code execution, or `pull`/`types` writes outside the
  project folder (path traversal through a file name such as `../../.bashrc`); `LEXIPLOY_TOKEN` is sent to a
  host other than `LEXIPLOY_API` (for example on redirect).
- **High:** TLS verification can be bypassed for the default `https://` API; the token appears in output,
  logs or MCP results; the install scripts accept an asset whose checksum does not match; script injection or
  a write token reachable from untrusted pull requests in the workflows.
- **Medium:** a translation string breaks out of the generated format (XML injection in `strings.xml` or XLIFF,
  quote breakout in `.strings`/`.po`/YAML) and changes other keys or resources; MCP arguments inject extra CLI
  options; unbounded memory or a hang on a crafted response.
- **Low:** silent data loss in pulled files, misleading error messages, crashes on malformed local files.

## Useful proof-of-concept types

- A unit test in the module (`#[cfg(test)]`) that feeds a crafted `serde_json::Value` to `split_name`,
  `write_format`, `write_xliff`, `write_yaml` or `mcp::handle` and checks the output.
- A small local HTTP server with `LEXIPLOY_API=http://127.0.0.1:<port>/api/v1` returning a crafted `/export`,
  run against a temporary directory.
- A workflow snippet showing the injection with the exact event payload.
