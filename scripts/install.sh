#!/bin/sh
# Installs the Lexiploy CLI from GitHub Releases.
#   curl -fsSL https://lexiploy.com/install.sh | sh
# Options (environment): LEXIPLOY_VERSION=0.4.0 (default: latest), LEXIPLOY_INSTALL_DIR=~/.local/bin
set -eu

repo="https://github.com/lexiploy-dev/cli"
dir="${LEXIPLOY_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)" in
  Linux) os="unknown-linux-musl" ;;
  Darwin) os="apple-darwin" ;;
  *) echo "lexiploy: unsupported system $(uname -s). On Windows use install.ps1." >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch="x86_64" ;;
  arm64 | aarch64) arch="aarch64" ;;
  *) echo "lexiploy: unsupported CPU $(uname -m)." >&2; exit 1 ;;
esac
# Rosetta: prefer the native binary on Apple Silicon.
if [ "$os" = "apple-darwin" ] && [ "$arch" = "x86_64" ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = "1" ]; then
  arch="aarch64"
fi
asset="lexiploy-$arch-$os.tar.gz"
if [ -n "${LEXIPLOY_VERSION:-}" ]; then
  url="$repo/releases/download/v${LEXIPLOY_VERSION#v}/$asset"
else
  url="$repo/releases/latest/download/$asset"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
echo "Downloading $url"
curl -fsSL -o "$tmp/$asset" "$url"
curl -fsSL -o "$tmp/$asset.sha256" "$url.sha256"
expected="$(cut -d ' ' -f 1 < "$tmp/$asset.sha256")"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum < "$tmp/$asset" | cut -d ' ' -f 1)"
else
  actual="$(shasum -a 256 < "$tmp/$asset" | cut -d ' ' -f 1)"
fi
if [ "$expected" != "$actual" ]; then
  echo "lexiploy: checksum mismatch for $asset" >&2
  exit 1
fi
tar -xzf "$tmp/$asset" -C "$tmp" lexiploy
mkdir -p "$dir"
mv "$tmp/lexiploy" "$dir/lexiploy"
chmod 755 "$dir/lexiploy"
echo "Installed $("$dir/lexiploy" --version) to $dir/lexiploy"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add $dir to your PATH, for example: export PATH=\"$dir:\$PATH\"" ;;
esac
