# Changelog

## 0.7.0 (not released yet)

**Security fix.**

- `push`, `pull` and `init` refuse a `files` pattern with an absolute path or `..`; `--out` of `types` and `pull --to`
  follows the same rule. If your `lexiploy.yml` has `files: ../...`, move it to the common parent folder and run the
  CLI there. Commands that do not use `files` are not affected.
- Files are not written through symbolic links that lead outside the project folder.
- `types` writes only `.ts` files.
- The MCP tools `lexiploy_types` and `lexiploy_publish` are marked destructive, so clients can ask before running them.
