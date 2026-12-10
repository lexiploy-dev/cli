#!/usr/bin/env node
// Runs the native Lexiploy binary for this platform. All binaries ship inside this package,
// so there is no install script and no optional dependency to go missing.
"use strict";
const { spawnSync } = require("node:child_process");
const { chmodSync, existsSync } = require("node:fs");
const { join } = require("node:path");

const targets = {
  "darwin-arm64": "aarch64-apple-darwin",
  "darwin-x64": "x86_64-apple-darwin",
  "linux-arm64": "aarch64-unknown-linux-musl",
  "linux-x64": "x86_64-unknown-linux-musl",
  "win32-x64": "x86_64-pc-windows-msvc",
  "win32-arm64": "x86_64-pc-windows-msvc",
};
const key = `${process.platform}-${process.arch}`;
const target = targets[key];
if (!target) {
  console.error(`lexiploy: no binary for ${key}. Other ways to install: https://github.com/lexiploy-dev/cli#install`);
  process.exit(1);
}
const binary = join(__dirname, "..", "vendor", target, process.platform === "win32" ? "lexiploy.exe" : "lexiploy");
if (!existsSync(binary)) {
  console.error(`lexiploy: ${binary} is missing. Reinstall the package.`);
  process.exit(1);
}
if (process.platform !== "win32") {
  try {
    chmodSync(binary, 0o755);
  } catch {
    // Read-only install: the file mode from the package is used as is.
  }
}
const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`lexiploy: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) process.kill(process.pid, result.signal);
process.exit(result.status ?? 1);
