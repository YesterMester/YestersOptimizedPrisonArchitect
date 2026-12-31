#!/usr/bin/env bash
# Builds everything into release/. The order matters: both installers contain the first two files.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

echo "=== 1. glu32.dll, the patch ==="
bash "$ROOT/dll/build.sh"

echo "=== 2. dowser_bypass.exe, starts the game without the Paradox Launcher ==="
bash "$ROOT/dowser_bypass/build.sh"

echo "=== 3. Windows program ==="
bash "$ROOT/win_patcher/build.sh"

echo "=== 4. Linux program ==="
cd "$ROOT/patcher"
cargo build --release --locked
cp -f target/release/YestersOptimizedPrisonArchitect "$ROOT/YestersOptimizedPrisonArchitect"

mkdir -p "$ROOT/release"
cp -f "$ROOT/YestersOptimizedPrisonArchitect" "$ROOT/YestersOptimizedPrisonArchitect.exe" "$ROOT/release/"
ls -l "$ROOT/release"
