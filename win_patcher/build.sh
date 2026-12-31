#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$DIR")"
RUSTC="$(PATH="$HOME/.cargo/bin:$PATH" command -v rustc)"
cd "$DIR" # rust-toolchain.toml in the folder above picks the compiler
SYSROOT="$($RUSTC --print sysroot)"
LLD="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
LIB_DIR="$SYSROOT/lib/rustlib/x86_64-pc-windows-gnullvm/lib"

mkdir -p "$DIR/build"
python3 "$DIR/../tools/make_res.py" "$DIR/build/details.res" YestersOptimizedPrisonArchitect.exe "Installer for the Prison Architect performance patch" --app

# Generate minimal Win32 import libraries (.lib) via lld-link
cat > "$DIR/build/kernel32.def" <<'EOF'
LIBRARY KERNEL32.dll
EXPORTS
  ExitProcess
  GetModuleHandleW
  GetModuleFileNameW
  GetCommandLineW
  GetFileAttributesW
  CreateFileW
  ReadFile
  WriteFile
  CloseHandle
  DeleteFileW
  MoveFileExW
  GetProcAddress
  GlobalAlloc
  GlobalLock
  GlobalUnlock
  GlobalFree
  GetFileSize
EOF

cat > "$DIR/build/user32.def" <<'EOF'
LIBRARY USER32.dll
EXPORTS
  RegisterClassExW
  CreateWindowExW
  DefWindowProcW
  ShowWindow
  UpdateWindow
  GetMessageW
  TranslateMessage
  DispatchMessageW
  PostQuitMessage
  SendMessageW
  GetWindowTextW
  SetWindowTextW
  EnableWindow
  MessageBoxW
  LoadCursorW
  OpenClipboard
  EmptyClipboard
  SetClipboardData
  CloseClipboard
  GetSysColorBrush
EOF

cat > "$DIR/build/gdi32.def" <<'EOF'
LIBRARY GDI32.dll
EXPORTS
  CreateFontW
  GetStockObject
EOF

cat > "$DIR/build/shell32.def" <<'EOF'
LIBRARY SHELL32.dll
EXPORTS
  ShellExecuteW
  SHBrowseForFolderW
  SHGetPathFromIDListW
EOF

cat > "$DIR/build/ole32.def" <<'EOF'
LIBRARY OLE32.dll
EXPORTS
  CoInitializeEx
  CoTaskMemFree
EOF

cat > "$DIR/build/advapi32.def" <<'EOF'
LIBRARY ADVAPI32.dll
EXPORTS
  RegOpenKeyExW
  RegQueryValueExW
  RegCloseKey
EOF

for lib in kernel32 user32 gdi32 shell32 ole32 advapi32; do
  "$LLD" -flavor link /DEF:"$DIR/build/$lib.def" /MACHINE:X64 /OUT:"$DIR/build/$lib.lib" >/dev/null
done

"$RUSTC" \
  --crate-type=lib \
  --edition=2021 \
  --target x86_64-pc-windows-gnullvm \
  -C opt-level=2 \
  -C panic=abort \
  -C relocation-model=pic \
  --remap-path-prefix="$SYSROOT=rust" \
  --remap-path-prefix="$DIR=." \
  --emit=obj \
  -o "$DIR/build/win_patcher.o" \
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
  /OUT:"$ROOT/YestersOptimizedPrisonArchitect.exe" \
  "$DIR/build/win_patcher.o" \
  "$DIR/build/details.res" \
  "$CORE_RLIB" \
  "$CB_RLIB" \
  "$DIR/build/kernel32.lib" \
  "$DIR/build/user32.lib" \
  "$DIR/build/gdi32.lib" \
  "$DIR/build/shell32.lib" \
  "$DIR/build/ole32.lib" \
  "$DIR/build/advapi32.lib"

rm -rf "$DIR/build"
ls -lh "$ROOT/YestersOptimizedPrisonArchitect.exe"
file "$ROOT/YestersOptimizedPrisonArchitect.exe"
