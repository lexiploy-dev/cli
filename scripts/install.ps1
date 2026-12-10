# Installs the Lexiploy CLI from GitHub Releases.
#   irm https://lexiploy.com/install.ps1 | iex
# Options (environment): LEXIPLOY_VERSION=0.4.0 (default: latest), LEXIPLOY_INSTALL_DIR
$ErrorActionPreference = "Stop"
$repo = "https://github.com/lexiploy-dev/cli"
$dir = if ($env:LEXIPLOY_INSTALL_DIR) { $env:LEXIPLOY_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\lexiploy" }
# x64 binary; Windows on ARM runs it through emulation.
$asset = "lexiploy-x86_64-pc-windows-msvc.zip"
$url = if ($env:LEXIPLOY_VERSION) { "$repo/releases/download/v$($env:LEXIPLOY_VERSION.TrimStart('v'))/$asset" } else { "$repo/releases/latest/download/$asset" }

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("lexiploy-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  Write-Host "Downloading $url"
  Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile (Join-Path $tmp $asset)
  Invoke-WebRequest -UseBasicParsing -Uri "$url.sha256" -OutFile (Join-Path $tmp "$asset.sha256")
  $expected = ((Get-Content (Join-Path $tmp "$asset.sha256") -Raw).Trim() -split '\s+')[0].ToLower()
  $actual = (Get-FileHash (Join-Path $tmp $asset) -Algorithm SHA256).Hash.ToLower()
  if ($expected -ne $actual) { throw "lexiploy: checksum mismatch for $asset" }
  Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath $tmp -Force
  New-Item -ItemType Directory -Path $dir -Force | Out-Null
  Copy-Item (Join-Path $tmp "lexiploy.exe") (Join-Path $dir "lexiploy.exe") -Force
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not (($userPath -split ';') -contains $dir)) {
  [Environment]::SetEnvironmentVariable("Path", (($userPath, $dir) | Where-Object { $_ }) -join ';', "User")
  Write-Host "Added $dir to your user PATH. Open a new terminal to use it."
}
Write-Host "Installed $(& (Join-Path $dir 'lexiploy.exe') --version) to $dir\lexiploy.exe"
