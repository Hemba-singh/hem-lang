#!/bin/sh
# Hem installer for macOS and Linux.
# Usage:  curl -fsSL https://raw.githubusercontent.com/Hemba-singh/hem-lang/main/install.sh | sh
set -e

repo="Hemba-singh/hem-lang"
version="${HEM_VERSION:-latest}"

if [ "$version" = "latest" ]; then
    api="https://api.github.com/repos/$repo/releases/latest"
else
    api="https://api.github.com/repos/$repo/releases/tags/$version"
fi

case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) artifact="hem-macos-arm64" ;;
    Darwin-x86_64) artifact="hem-macos-x86_64" ;;
    Linux-x86_64) artifact="hem-linux-x86_64" ;;
    Linux-aarch64) artifact="hem-linux-aarch64" ;;
    *) echo "error: unsupported platform $(uname -s)-$(uname -m)"; exit 1 ;;
esac

echo "Fetching Hem release info..."
json=$(curl -fsSL "$api") || { echo "error: could not reach GitHub releases"; exit 1; }

url=$(printf '%s' "$json" | grep -o "\"browser_download_url\": *\"[^\"]*/$artifact.tar.gz\"" | head -1 | cut -d'"' -f4)
if [ -z "$url" ]; then
    echo "error: no $artifact build found in this release"
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $(basename "$url")..."
curl -fsSL "$url" | tar -xz -C "$tmp"

install_dir="${HEM_INSTALL_DIR:-$HOME/.hem/bin}"
mkdir -p "$install_dir"
cp "$tmp/hem/hemc" "$install_dir/hemc"
chmod +x "$install_dir/hemc"

case ":$PATH:" in
    *":$install_dir:"*) ;;
    *)
        shell_rc="$HOME/.profile"
        [ -n "$ZSH_VERSION" ] && shell_rc="$HOME/.zshrc"
        printf '\nexport PATH="%s:$PATH"\n' "$install_dir" >> "$shell_rc"
        echo "Added $install_dir to PATH in $shell_rc (restart your shell or: export PATH=\"$install_dir:\$PATH\")"
        ;;
esac

echo ""
echo "Hem installed! Verify with:"
echo "  $install_dir/hemc --version"
echo ""
echo "Then start coding:"
echo "  hemc new hello && hemc run hello/src/main.hem"
echo ""
echo "Note: Hem compiles via rustc, so you also need a Rust toolchain:"
echo "  https://rustup.rs"
