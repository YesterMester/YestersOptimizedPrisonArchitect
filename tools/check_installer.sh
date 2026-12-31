#!/bin/bash
# Installs and uninstalls in a made-up game folder with the Linux program and checks every file.
P="$(cd "$(dirname "$0")/.." && pwd)"; T="$(mktemp -d)"; ok=0; bad=0
export HOME=$T/home; mkdir -p "$HOME"
check() { if eval "$2"; then ok=$((ok+1)); else bad=$((bad+1)); echo "WRONG: $1"; fi; }
fresh() { rm -rf "$T/g"; mkdir -p "$T/g/Launcher"; printf 'MZ the game' > "$T/g/Prison Architect64.exe"; printf 'original launcher 1' > "$T/g/Launcher/dowser.exe"; G="$T/g"; }
L="$P/YestersOptimizedPrisonArchitect"
fresh; $L --apply "$G" >/dev/null; r=$?
check 'installs' "[ $r = 0 ] && cmp -s '$P/dll/glu32.dll' '$G/glu32.dll'"
check 'no mega settings' "! grep -qi mega '$G/yester_perf.ini'"
check 'launcher replaced, original kept' "grep -q 'original launcher 1' '$G/Launcher/dowser.exe.yester_bak' && grep -qa YESTER_DOWSER '$G/Launcher/dowser.exe'"
check 'graphics setting written' "grep -q mesa_glthread '$HOME/.drirc'"
$L --apply "$G" >/dev/null; check 'second install keeps the original' "grep -q 'original launcher 1' '$G/Launcher/dowser.exe.yester_bak'"
printf 'original launcher 2' > "$G/Launcher/dowser.exe"; $L --apply "$G" >/dev/null
check 'newer original after a Steam update is kept' "grep -q 'original launcher 2' '$G/Launcher/dowser.exe.yester_bak'"
touch "$G/main.dat.yester_fast" "$G/yester_perf.log" "$G/yester_stats.csv"; $L --revert "$G" >/dev/null
check 'uninstall leaves only the game' "[ \"\$(cd '$G'; find . -type f | sort | tr '\n' ' ')\" = './Launcher/dowser.exe ./Prison Architect64.exe ' ] && grep -q 'original launcher 2' '$G/Launcher/dowser.exe'"
check 'graphics setting removed' "[ ! -e '$HOME/.drirc' ]"
fresh; printf 'somebody elses file' > "$G/glu32.dll"; $L --revert "$G" >/dev/null; check 'uninstall spares a foreign glu32.dll' "grep -q somebody '$G/glu32.dll'"
$L --apply "$G" >/dev/null; check 'foreign glu32.dll set aside' "grep -q somebody '$G/glu32.dll.yester_bak'"; $L --revert "$G" >/dev/null; check 'foreign glu32.dll comes back' "grep -q somebody '$G/glu32.dll' && [ ! -e '$G/glu32.dll.yester_bak' ]"
fresh; $L --apply --preset mega "$G" >/dev/null 2>&1; check 'mega preset is gone' "[ $? != 0 ] && [ ! -e '$G/glu32.dll' ]"
fresh; $L --apply --no-skip-launcher "$G" >/dev/null; check 'launcher can stay' "grep -q 'original launcher 1' '$G/Launcher/dowser.exe' && [ ! -e '$G/Launcher/dowser.exe.yester_bak' ]"
fresh; printf 'an older version, it reads yester_perf.ini' > "$G/glu32.dll"; printf 'mega_needs_timeslice=4\nplanning_dirty_fix=1\n' > "$G/yester_perf.ini"; $L --apply "$G" >/dev/null
check 'update from an older version' "cmp -s '$P/dll/glu32.dll' '$G/glu32.dll' && [ ! -e '$G/glu32.dll.yester_bak' ] && ! grep -q mega '$G/yester_perf.ini'"
fresh; $L --apply "$G" >/dev/null; chmod a-w "$G/Launcher"; $L --revert "$G" >/dev/null 2>&1; check 'a failed uninstall is reported' "[ $? != 0 ]"; chmod u+w "$G/Launcher"
echo "Installer: $ok checks right, $bad wrong"; rm -rf "$T"; [ "$bad" = 0 ]
