# Patch guidelines

- Keep fixes narrow: change only what the vulnerability needs. Keep the command line, the MCP tool names and
  schemas, and the output formats unchanged unless the fix requires it.
- No dependency major upgrades; `Cargo.lock` is committed and builds use `--locked`.
- Add a regression test next to the code (`#[cfg(test)] mod tests`) that fails before the fix.
- Before submitting, run:

  ```sh
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked
  ```

  or in Docker with no network: `docker build -f .oss-scanner/Dockerfile -t oss-cli . && docker run --rm --network none oss-cli`.
- Format with `cargo fmt` (settings in `rustfmt.toml`).
