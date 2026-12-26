#!/bin/sh
# Install csf (ctrlshiftf) from the latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/idealformstudio/ctrlshiftf/main/install.sh | sh
#
#   CSF_VERSION=v0.1.0     install that tag instead of the latest release
#   CSF_INSTALL_DIR=/path   where to put csf (default: ~/.local/bin)
#
# Linux (x86_64, aarch64) and macOS on Apple silicon. Anything else:
# cargo install ctrlshiftf.
set -eu

repo="idealformstudio/ctrlshiftf"
dir="${CSF_INSTALL_DIR:-$HOME/.local/bin}"

os=$(uname -s)
arch=$(uname -m)
case "$os" in
  Linux)  os_part="unknown-linux-musl" ;;
  Darwin) os_part="apple-darwin" ;;
  *) echo "csf: no prebuilt binary for $os; try: cargo install --git https://github.com/idealformstudio/ctrlshiftf" >&2; exit 1 ;;
esac
case "$arch" in
  x86_64|amd64)  arch_part="x86_64" ;;
  arm64|aarch64) arch_part="aarch64" ;;
  *) echo "csf: no prebuilt binary for $os $arch; try: cargo install --git https://github.com/idealformstudio/ctrlshiftf" >&2; exit 1 ;;
esac
if [ "$os" = Darwin ] && [ "$arch_part" = x86_64 ]; then
  echo "csf: no prebuilt binary for Intel Macs; try: cargo install --git https://github.com/idealformstudio/ctrlshiftf" >&2; exit 1
fi
target="$arch_part-$os_part"
asset="csf-$target.tar.gz"

if [ -n "${CSF_VERSION:-}" ]; then
  base="https://github.com/$repo/releases/download/$CSF_VERSION"
else
  base="https://github.com/$repo/releases/latest/download"
fi

if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL "$1" -o "$2"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -q "$1" -O "$2"; }
else
  echo "csf: need curl or wget" >&2; exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "fetching $asset"
fetch "$base/$asset" "$tmp/$asset"
fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"

want=$(grep " $asset\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)
if command -v sha256sum >/dev/null 2>&1; then
  have=$(sha256sum "$tmp/$asset" | cut -d' ' -f1)
else
  have=$(shasum -a 256 "$tmp/$asset" | cut -d' ' -f1)
fi
if [ -z "$want" ] || [ "$want" != "$have" ]; then
  echo "csf: checksum mismatch for $asset" >&2; exit 1
fi

tar xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$dir"
install -m 755 "$tmp/csf-$target/csf" "$dir/csf"
echo "installed $("$dir/csf" --version) to $dir/csf"

case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "note: $dir is not on your PATH" ;;
esac
