#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
RUSTC="$(PATH="$HOME/.cargo/bin:$PATH" command -v rustc)"
cd "$DIR" # rust-toolchain.toml in the folder above picks the compiler
SYSROOT="$($RUSTC --print sysroot)"
LLD="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
LIB_DIR="$SYSROOT/lib/rustlib/x86_64-pc-windows-gnullvm/lib"

mkdir -p "$DIR/build"
python3 "$DIR/../tools/make_res.py" "$DIR/build/details.res" dowser.exe "Starts Prison Architect without the Paradox Launcher" --app

cat > "$DIR/build/kernel32.def" <<'EOF'
LIBRARY KERNEL32.dll
EXPORTS
  GetModuleFileNameW
  GetCommandLineW
  GetFileAttributesW
  CreateProcessW
  WaitForSingleObject
  GetExitCodeProcess
  CloseHandle
  ExitProcess
EOF

cat > "$DIR/build/user32.def" <<'EOF'
LIBRARY USER32.dll
EXPORTS
  MessageBoxW
EOF

"$LLD" -flavor link /DEF:"$DIR/build/kernel32.def" /MACHINE:X64 /OUT:"$DIR/build/kernel32.lib" >/dev/null
"$LLD" -flavor link /DEF:"$DIR/build/user32.def"   /MACHINE:X64 /OUT:"$DIR/build/user32.lib"   >/dev/null

"$RUSTC" \
  --crate-type=lib \
  --edition=2021 \
  --target x86_64-pc-windows-gnullvm \
  -C opt-level=s \
  -C panic=abort \
  -C relocation-model=pic \
  --remap-path-prefix="$SYSROOT=rust" \
  --remap-path-prefix="$DIR=." \
  --emit=obj \
  -o "$DIR/build/dowser_bypass.o" \
  "$DIR/src/main.rs"

CORE_RLIB=$(ls "$LIB_DIR"/libcore-*.rlib | head -n1)
CB_RLIB=$(ls "$LIB_DIR"/libcompiler_builtins-*.rlib | head -n1)

"$LLD" -flavor link \
  /SUBSYSTEM:WINDOWS \
  /ENTRY:WinMainCRTStartup \
  /MACHINE:X64 \
  /OPT:REF \
  /OPT:ICF \
  /Brepro \
  /OUT:"$DIR/dowser_bypass.exe" \
  "$DIR/build/dowser_bypass.o" \
  "$DIR/build/details.res" \
  "$CORE_RLIB" \
  "$CB_RLIB" \
  "$DIR/build/kernel32.lib" \
  "$DIR/build/user32.lib"

rm -rf "$DIR/build"
ls -lh "$DIR/dowser_bypass.exe"
file "$DIR/dowser_bypass.exe"
strings "$DIR/dowser_bypass.exe" | grep -E "YESTER_DOWSER|Prison Architect64|launched-from-launcher"
