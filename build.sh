#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds dist/kom.exe, dist/kom-win64.zip and dist/SHA256SUMS from Linux: Rust, target x86_64-pc-windows-msvc through cargo-xwin
# (cargo install cargo-xwin); the version resource needs llvm-rc (RC=/path/to/llvm-rc if it is not in the PATH).
# Version = VERSION file (copied into Cargo.toml). GitHub repository for updates ("owner/repo", built into the
# executable): KOM_UPDATE_REPO (default komavil/kom; empty = updates disabled).
set -euo pipefail
cd "$(dirname "$0")"
V=$(tr -d ' \n' < VERSION)
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "VERSION rejected: $V" >&2; exit 1; }
export KOM_UPDATE_REPO="${KOM_UPDATE_REPO-komavil/kom}"
[[ -z "$KOM_UPDATE_REPO" || "$KOM_UPDATE_REPO" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || { echo "repository rejected: $KOM_UPDATE_REPO" >&2; exit 1; }
export RC="${RC:-llvm-rc}"
sed -i "0,/^version = \".*\"/s//version = \"$V\"/" Cargo.toml
# build paths of the machine kept out of the executable (panic messages)
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="--remap-path-prefix=$PWD=/kom --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/rustup"
cargo xwin build --release --target x86_64-pc-windows-msvc
mkdir -p dist
cp target/x86_64-pc-windows-msvc/release/kom.exe dist/kom.exe
rm -f dist/kom-win64.zip dist/kom.exe.sha256
python3 -m zipfile -c dist/kom-win64.zip dist/kom.exe README.md LICENSE
(cd dist && sha256sum kom.exe kom-win64.zip > SHA256SUMS)   # checked by the built-in update before kom.exe is replaced
echo "kom $V: $(stat -c %s dist/kom.exe) bytes, sha256 $(cut -d' ' -f1 dist/SHA256SUMS | head -1)"
