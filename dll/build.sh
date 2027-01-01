#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR" # rust-toolchain.toml in the folder above picks the compiler
SYSROOT="$(rustc --print sysroot)"
LLD_LINK="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/gcc-ld/lld-link"

"$LLD_LINK" /DEF:"$DIR/kernel32.def" /MACHINE:X64 /OUT:"$DIR/kernel32.lib"
python3 "$DIR/../tools/make_res.py" "$DIR/glu32.res" glu32.dll "Performance patch for Prison Architect"

rustc --target x86_64-pc-windows-gnullvm \
  --crate-type lib \
  --emit=obj \
  -C opt-level=3 \
  -C panic=abort \
  -C lto=fat \
  -C codegen-units=1 \
  --remap-path-prefix="$SYSROOT=rust" \
  --remap-path-prefix="$DIR=dll" \
  "$DIR/src/lib.rs" -o "$DIR/yester_perf.o"

CORE_RLIB="$(ls "$SYSROOT"/lib/rustlib/x86_64-pc-windows-gnullvm/lib/libcore-*.rlib | head -n 1)"
CB_RLIB="$(ls "$SYSROOT"/lib/rustlib/x86_64-pc-windows-gnullvm/lib/libcompiler_builtins-*.rlib | head -n 1)"

# Windows needs all functions of its glu32.dll, see src/glu.rs.
REST=($(grep -oE '[0-9]+ glu[A-Za-z0-9]+' "$DIR/src/glu.rs" | sed 's/.* /\/EXPORT:/'))

"$LLD_LINK" /DLL /NOIMPLIB /ENTRY:DllMain /SUBSYSTEM:WINDOWS /MACHINE:X64 /OPT:REF /OPT:ICF /Brepro \
  /EXPORT:gluUnProject \
  /EXPORT:gluBuild2DMipmaps \
  /EXPORT:gluLookAt \
  /EXPORT:gluPerspective \
  /EXPORT:gluOrtho2D \
  /EXPORT:gluErrorString \
  "${REST[@]}" \
  "$DIR/yester_perf.o" \
  "$CORE_RLIB" \
  "$CB_RLIB" \
  "$DIR/kernel32.lib" \
  "$DIR/glu32.res" \
  /OUT:"$DIR/glu32.dll"

ls -lh "$DIR/glu32.dll"
file "$DIR/glu32.dll"
rm -f "$DIR/yester_perf.o" "$DIR/kernel32.lib" "$DIR/glu32.res"
