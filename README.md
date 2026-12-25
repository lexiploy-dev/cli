# Lexiploy CLI

Command line client for [Lexiploy](https://lexiploy.com): push i18next JSON, YAML or XLIFF files, translate them,
publish versions to environments and pull them back, or export Android, iOS, Flutter and gettext files.

One small native binary with no runtime dependencies. MIT licensed.

## Install

| Where | Command |
|---|---|
| npm (any OS with Node.js) | `npm install -g lexiploy` or `npx lexiploy <command>` |
| macOS, Linux | `curl -fsSL https://lexiploy.com/install.sh \| sh` |
| Windows (PowerShell) | `irm https://lexiploy.com/install.ps1 \| iex` |
| Homebrew | `brew install lexiploy-dev/tap/lexiploy` |
| Scoop | `scoop bucket add lexiploy https://github.com/lexiploy-dev/scoop-bucket` then `scoop install lexiploy` |
| Docker | `docker run --rm -v "$PWD:/work" -e LEXIPLOY_TOKEN ghcr.io/lexiploy-dev/cli push` |
| GitHub Actions | `uses: lexiploy-dev/setup@v1` |
| Debian, Ubuntu, Fedora, Alpine | `.deb`, `.rpm` and `.apk` files on the [releases page](https://github.com/lexiploy-dev/cli/releases) |
| Python | wheels (`.whl`) on the [releases page](https://github.com/lexiploy-dev/cli/releases): `pip install <wheel URL>` |
| From source | `cargo install --git https://github.com/lexiploy-dev/cli` |

These are the only official channels. Lexiploy is not on PyPI, the AUR or winget: a package with this name there is not ours.

Every release lists SHA-256 checksums in `SHA256SUMS`; the install scripts verify them.

## Quick start

```sh
export LEXIPLOY_TOKEN=...          # Integrations page of your project at lexiploy.com
lexiploy init --project shop --source en --locales en,de,uk
lexiploy push                      # send the source language
lexiploy translate --locales de,uk --missing --yes
lexiploy publish --note "first release"
lexiploy pull                      # write locales/<locale>/<namespace>.json
```

## Commands

| Command | What it does |
|---|---|
| `init --project <slug> [--source en] [--locales en,uk] [--files <pattern>]` | Creates `lexiploy.yml`. |
| `push [--with-translations] [--prune]` | Uploads the source language files, optionally with existing translations; `--prune` archives keys that are gone. |
| `pull [--env production] [--force]` | Writes the files of an environment, keeping the key order and nesting of the files on disk. Refuses to drop local keys the environment lacks unless `--force`. |
| `pull --to android\|ios\|arb\|po --out <dir>` | Exports native files: Android `strings.xml`, iOS `.strings` and `.stringsdict`, Flutter `.arb`, gettext `.po`. |
| `validate` | Checks variables in translations; exits with 1 on errors. |
| `publish [--note <text>]` | Creates a version and deploys it to the default environment. |
| `promote --to <env> (--version <n> \| --from <env>)` | Moves a version to another environment. |
| `rollback --env <env>` | Returns an environment to its previous version. |
| `types [--out src/i18n.d.ts]` | Writes a TypeScript union of all keys. |
| `translate --locales de,uk [--missing] [--yes]` | Estimates AI translation credits; `--yes` runs it and writes drafts. |
| `mcp` | Runs a Model Context Protocol server on stdio, so AI agents can use these commands as tools. |
| `version` | Prints the version. |

`--out` and the `files` pattern must stay inside the project folder: absolute paths and `..` are refused, and `types`
writes only `.ts` files. To write to a sibling folder, keep `lexiploy.yml` in the common parent folder and run there.

## AI agents (MCP)

`lexiploy mcp` exposes the commands as MCP tools (`lexiploy_push`, `lexiploy_pull`, `lexiploy_validate`,
`lexiploy_publish`, `lexiploy_promote`, `lexiploy_rollback`, `lexiploy_types`, `lexiploy_translate`, `lexiploy_init`).
The tools work in the folder the server starts in, so start it from the project that holds `lexiploy.yml`.

Claude Code:

```sh
claude mcp add lexiploy --env LEXIPLOY_TOKEN=your-token -- lexiploy mcp
```

Other clients (Cursor, VS Code, Claude Desktop and so on):

```json
{
  "mcpServers": {
    "lexiploy": {
      "command": "lexiploy",
      "args": ["mcp"],
      "env": { "LEXIPLOY_TOKEN": "your-token" }
    }
  }
}
```

The server is also listed in the [MCP Registry](https://registry.modelcontextprotocol.io) as
`io.github.lexiploy-dev/cli`, running from the Docker image.

## Configuration

`lexiploy.yml` in the project root:

```yaml
project: shop
format: i18next
source_locale: en
files: locales/{locale}/{namespace}.json
pull:
  env: production
  locales: [en, de, uk]
```

### File formats

The extension in `files` sets the format of your project files; `push` reads them and `pull` writes them back
in the same format, keeping the key order of the file on disk.

| Extension | Format | Notes |
|---|---|---|
| `.json` | i18next JSON | Flat or nested keys, plural suffixes (`_one`, `_other`), `{{variables}}`. |
| `.yml`, `.yaml` | YAML | Nested keys. A file wrapped in its locale (`en:` at the top, as in Rails) stays wrapped. |
| `.xlf`, `.xliff` | XLIFF 1.2 or 2.0 | Unit `id` is the key. The source language file gives `<source>`, the other languages give `<target>`; units without a target are not sent. Inline placeholders such as `<x id="0"/>` are kept. `pull` writes the version the file already uses (1.2 for new files). |

For example `files: config/locales/{locale}/{namespace}.yml` or `files: i18n/{locale}/{namespace}.xlf`.
Variables are checked in the i18next form `{{name}}`; other forms (`%{name}`) are stored and returned as text.

Environment variables: `LEXIPLOY_TOKEN` (required for API commands), `LEXIPLOY_API` (default
`https://lexiploy.com/api/v1`). HTTPS uses the operating system's certificate store, and `HTTPS_PROXY` is honoured.

Full guide: https://lexiploy.com/integrate.md

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

Releases: bump `version` in `Cargo.toml`, commit, tag `vX.Y.Z` and push the tag. The release workflow builds
the binaries, Linux packages, the npm package and the Docker image; Homebrew and Scoop update within an hour.

## License

MIT, see [LICENSE](LICENSE).
