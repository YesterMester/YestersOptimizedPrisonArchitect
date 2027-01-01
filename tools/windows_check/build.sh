#!/usr/bin/env bash
# Builds windows-check.exe, and a glu32.dll like the one of v3.4.0 that it must not start with.
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-$DIR/build}"
mkdir -p "$DIR/build" "$OUT"
cd "$DIR" # rust-toolchain.toml in the folder above picks the compiler
RUSTC="$(PATH="$HOME/.cargo/bin:$PATH" command -v rustc)"
SYSROOT="$($RUSTC --print sysroot)"
LLD="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
LIB_DIR="$SYSROOT/lib/rustlib/x86_64-pc-windows-gnullvm/lib"
SIX="gluUnProject gluBuild2DMipmaps gluLookAt gluPerspective gluOrtho2D gluErrorString"

library() { # name of the DLL, its functions
  printf 'LIBRARY %s.dll\nEXPORTS\n' "$1" > "$DIR/build/$1.def"; printf '  %s\n' ${*:2} >> "$DIR/build/$1.def"
  "$LLD" -flavor link /DEF:"$DIR/build/$1.def" /MACHINE:X64 /OUT:"$DIR/build/$1.lib" >/dev/null
}
library KERNEL32 ExitProcess GetModuleHandleW GetModuleFileNameW GetProcAddress GetStdHandle WriteFile
library OPENGL32 wglGetCurrentContext
library GLU32 $SIX

"$RUSTC" --crate-type=lib --edition=2021 --target x86_64-pc-windows-gnullvm -A warnings \
  -C opt-level=s -C panic=abort --emit=obj -o "$DIR/build/check.o" "$DIR/main.rs"
"$LLD" -flavor link /SUBSYSTEM:CONSOLE /ENTRY:start /MACHINE:X64 /OPT:REF /OUT:"$OUT/windows-check.exe" "$DIR/build/check.o" \
  "$LIB_DIR"/libcore-*.rlib "$LIB_DIR"/libcompiler_builtins-*.rlib \
  "$DIR/build/OPENGL32.lib" "$DIR/build/GLU32.lib" "$DIR/build/KERNEL32.lib"

# Only six functions. They are never called, the program must not even start.
printf '#![no_std]\n#[panic_handler] fn p(_: &core::panic::PanicInfo) -> ! { loop {} }\n#[no_mangle] pub extern "system" fn DllMain(_: usize, _: u32, _: usize) -> i32 { 1 }\n' > "$DIR/build/six.rs"
for f in $SIX; do printf '#[no_mangle] pub extern "system" fn %s() {}\n' "$f"; done >> "$DIR/build/six.rs"
"$RUSTC" --crate-type=lib --edition=2021 --target x86_64-pc-windows-gnullvm -A warnings \
  -C opt-level=s -C panic=abort --emit=obj -o "$DIR/build/six.o" "$DIR/build/six.rs"
"$LLD" -flavor link /DLL /NOIMPLIB /ENTRY:DllMain /SUBSYSTEM:WINDOWS /MACHINE:X64 $(printf '/EXPORT:%s ' $SIX) \
  "$DIR/build/six.o" /OUT:"$OUT/six-functions.dll"
ls -l "$OUT"/*.exe "$OUT"/*.dll
