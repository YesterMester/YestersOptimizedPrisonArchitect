# Runs on a real Windows, for every build: does a program start that needs the same DLLs as the game?
param([Parameter(Mandatory)][string]$Tools, [Parameter(Mandatory)][string]$Release)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Check -Name Errors -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint mode);'
[void][Check.Errors]::SetErrorMode(0x8003) # no message windows, nobody could close them here

function Run([string]$File, [string]$Arguments = '') {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $File
    $info.Arguments = $Arguments
    $info.WorkingDirectory = Split-Path $File
    $info.UseShellExecute = $false
    $process = [System.Diagnostics.Process]::Start($info)
    if (-not $process.WaitForExit(60000)) { $process.Kill(); throw "$File does not end" }
    '0x{0:X8}' -f $process.ExitCode
}
function Expect([string]$What, [string]$Is, [string]$Should) {
    if ($Is -ne $Should) { throw "WRONG: $What is $Is and should be $Should" }
    Write-Host "right: $What is $Is"
}
function Folder([string]$Name) {
    $path = Join-Path ([System.IO.Path]::GetTempPath()) "yopa-$Name"
    if (Test-Path $path) { Remove-Item $path -Recurse -Force }
    [void](New-Item $path -ItemType Directory)
    $path
}
$Tools = (Resolve-Path $Tools).Path
$Release = (Resolve-Path $Release).Path
Write-Host ([System.Environment]::OSVersion.VersionString)

Write-Host '--- a glu32.dll with only the six functions of the game, as in v3.4.0'
$old = Folder 'old'
Copy-Item "$Tools\windows-check.exe" $old
Copy-Item "$Tools\six-functions.dll" "$old\glu32.dll"
Expect 'the exit code' (Run "$old\windows-check.exe") '0xC0000139'

Write-Host '--- installed with the real installer'
$game = Folder 'game'
[void](New-Item "$game\Launcher" -ItemType Directory)
Copy-Item "$Tools\windows-check.exe" "$game\Prison Architect64.exe"
Set-Content "$game\Launcher\dowser.exe" 'the original' -NoNewline
Copy-Item "$Release\YestersOptimizedPrisonArchitect.exe" $game
Expect 'installing' (Run "$game\YestersOptimizedPrisonArchitect.exe" '--apply') '0x00000000'
Expect 'the settings file' (Test-Path "$game\yester_perf.ini") 'True'
# Under a name of its own: the patch only changes the real game.
Copy-Item "$Tools\windows-check.exe" $game
Expect 'the exit code' (Run "$game\windows-check.exe") '0x00000000'

Write-Host '--- under the name of the game: the patch starts, does not find the game, leaves it alone'
Expect 'the exit code' (Run "$game\Prison Architect64.exe") '0x00000000'
$log = Get-Content "$game\yester_perf.log" -Raw
Write-Host $log
Expect 'a native Windows in the log' ($log -match 'Environment: Native Windows') 'True'

Write-Host '--- the starter that replaces the Paradox Launcher'
Move-Item "$game\glu32.dll" "$game\glu32.kept"
# 0x0A: the program has started, and has noticed that no glu32.dll is beside it.
Expect 'the exit code' (Run "$game\Launcher\dowser.exe") '0x0000000A'
Move-Item "$game\glu32.kept" "$game\glu32.dll"

Write-Host '--- uninstalled'
Expect 'uninstalling' (Run "$game\YestersOptimizedPrisonArchitect.exe" '--revert') '0x00000000'
Expect 'the patch' (Test-Path "$game\glu32.dll") 'False'
Expect 'the original launcher' (Get-Content "$game\Launcher\dowser.exe" -Raw) 'the original'
Write-Host 'Everything right on Windows.'
