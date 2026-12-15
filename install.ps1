# Hem installer for Windows.
# Usage:  irm https://raw.githubusercontent.com/Hemba-singh/hem-lang/main/install.ps1 | iex
# or download and run:  powershell -ExecutionPolicy Bypass -File install.ps1

$ErrorActionPreference = "Stop"

$repo = "Hemba-singh/hem-lang"
$version = if ($env:HEM_VERSION) { $env:HEM_VERSION } else { "latest" }
if ($version -eq "latest") {
    $release = "https://api.github.com/repos/$repo/releases/latest"
} else {
    $release = "https://api.github.com/repos/$repo/releases/tags/$version"
}

Write-Host "Fetching Hem release info..."
try {
    $info = Invoke-RestMethod -Uri $release -UseBasicParsing
} catch {
    Write-Error "Could not reach GitHub releases: $_"
    exit 1
}

$asset = $info.assets | Where-Object { $_.name -eq "hem-windows-x86_64.tar.gz" } | Select-Object -First 1
if (-not $asset) {
    Write-Error "No Windows build found in release $($info.tag_name)."
    exit 1
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("hem-install-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
$tgz = Join-Path $tmp $asset.name

Write-Host "Downloading $($asset.name)..."
Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $tgz -UseBasicParsing

Write-Host "Extracting..."
tar -xzf $tgz -C $tmp

$installDir = if ($env:HEM_INSTALL_DIR) { $env:HEM_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Hem\bin" }
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item (Join-Path $tmp "hem\hemc.exe") (Join-Path $installDir "hemc.exe") -Force

Remove-Item -Recurse -Force $tmp

if ($env:PATH -notlike "*$installDir*") {
    $userPath = [Environment]::GetEnvironmentVariable("PATH", "User")
    [Environment]::SetEnvironmentVariable("PATH", "$userPath;$installDir", "User")
    $env:PATH += ";$installDir"
    Write-Host ""
    Write-Host "Added $installDir to your PATH (restart your terminal to pick it up everywhere)."
}

Write-Host ""
Write-Host "Hem installed! Verify with:"
Write-Host "  hemc --version"
Write-Host ""
Write-Host "Then start coding:"
Write-Host "  hemc new hello && hemc run hello/src/main.hem"
Write-Host ""
Write-Host "Note: Hem compiles via rustc, so you also need a Rust toolchain:"
Write-Host "  https://rustup.rs"
