# Installs, starts and uninstalls the packages that package.ps1 made. Meant for a CI machine.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (-not $env:CI) { throw 'This script installs and uninstalls Keywright. Run it on a CI machine.' }
$log = 'dist/package-test.log'
function Say($text) { $text | Tee-Object -Append $log }
function Assert($ok, $text) { if (-not $ok) { Say "FAILED $text"; throw $text }; Say "ok $text" }

# The runner has no graphics driver, so a window is expected to fail there. What must work is
# the executable itself: it starts, creates its data and leaves a log.
function Start-Briefly($exe) {
    $p = Start-Process $exe -PassThru
    Start-Sleep 6
    $state = if ($p.HasExited) { "ended with $($p.ExitCode)" } else { "running, window '$($p.MainWindowTitle)'" }
    if (-not $p.HasExited) { Stop-Process -Id $p.Id; $p.WaitForExit() }
    $state
}

$setup = (Get-Item dist/*-setup.exe).FullName
$p = Start-Process $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER' -Wait -PassThru
Assert ($p.ExitCode -eq 0) 'installer finishes'
$dir = "$env:LOCALAPPDATA\Programs\Keywright"
Assert (Test-Path "$dir\keywright.exe") 'program is installed'
Assert (Test-Path "$dir\THIRD_PARTY.html") 'license notices are installed'
Say "installed program: $(Start-Briefly "$dir\keywright.exe")"
Assert (Test-Path "$env:APPDATA\Keywright\data\app.toml", "$env:APPDATA\Keywright\data\keywright.log" -PathType Leaf | Where-Object { $_ }) 'data folder is used'
$p = Start-Process "$dir\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
Start-Sleep 3
Assert (-not (Test-Path "$dir\keywright.exe")) 'program is uninstalled'
Assert (Test-Path "$env:APPDATA\Keywright\data") 'history is kept on uninstall'

$unpacked = Join-Path $env:RUNNER_TEMP 'portable'
Expand-Archive (Get-Item dist/*-portable.zip) $unpacked
$exe = (Get-ChildItem $unpacked -Recurse -Filter keywright.exe).FullName
Say "portable program: $(Start-Briefly $exe)"
Assert (Test-Path (Join-Path (Split-Path $exe) 'data\keywright.log')) 'portable version keeps its data beside the program'
Say "executable size: $([math]::Round((Get-Item target/release/keywright.exe).Length / 1MB, 1)) MB"
