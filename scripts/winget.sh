#!/bin/sh
# Writes the winget manifests (Lexiploy.CLI) for a release, laid out as in microsoft/winget-pkgs.
#   scripts/winget.sh <version> <SHA256SUMS> <out dir>
set -eu
version="$1"; sums="$2"; out="$3"
asset=lexiploy-x86_64-pc-windows-msvc.zip
hash=$(grep " $asset\$" "$sums" | cut -d ' ' -f 1 | tr a-f A-F)
[ -n "$hash" ] || { echo "missing $asset in $sums" >&2; exit 1; }
dir="$out/manifests/l/Lexiploy/CLI/$version"
mkdir -p "$dir"
cat > "$dir/Lexiploy.CLI.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.1.10.0.schema.json
PackageIdentifier: Lexiploy.CLI
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.10.0
YAML
cat > "$dir/Lexiploy.CLI.installer.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.1.10.0.schema.json
PackageIdentifier: Lexiploy.CLI
PackageVersion: $version
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
  - RelativeFilePath: lexiploy.exe
    PortableCommandAlias: lexiploy
Installers:
  - Architecture: x64
    InstallerUrl: https://github.com/lexiploy-dev/cli/releases/download/v$version/$asset
    InstallerSha256: $hash
ManifestType: installer
ManifestVersion: 1.10.0
YAML
cat > "$dir/Lexiploy.CLI.locale.en-US.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.1.10.0.schema.json
PackageIdentifier: Lexiploy.CLI
PackageVersion: $version
PackageLocale: en-US
Publisher: Lexiploy
PublisherUrl: https://lexiploy.com
PublisherSupportUrl: https://github.com/lexiploy-dev/cli/issues
PackageName: Lexiploy CLI
PackageUrl: https://github.com/lexiploy-dev/cli
License: MIT
LicenseUrl: https://github.com/lexiploy-dev/cli/blob/main/LICENSE
ShortDescription: Push, publish and pull i18next translations with Lexiploy
Description: Command line client for Lexiploy. Push i18next JSON files, translate them, publish versions to environments and pull them back, or export Android, iOS, Flutter and gettext files.
Moniker: lexiploy
Tags:
  - i18n
  - i18next
  - localization
  - translation
  - cli
ManifestType: defaultLocale
ManifestVersion: 1.10.0
YAML
