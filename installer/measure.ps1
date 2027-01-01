# Measures size, start-up time, memory and processor use of a built keywright.exe with its own
# temporary data folder. Opens the window twice for about 40 seconds in total.
# Usage: installer/measure.ps1 <keywright.exe> [demo_data.exe]
param([Parameter(Mandatory)][string]$Exe, [string]$DemoData)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);
'@
$data = Join-Path ([IO.Path]::GetTempPath()) "keywright-measure-$PID"
New-Item -ItemType Directory $data | Out-Null
if ($DemoData) { & $DemoData $data 1000 }
# The test must keep running when the person at the computer uses another window.
"[typing]`nfocus_loss = `"Continue`"`n[shortcuts]`nnew_test = `"F6`"`n" | Set-Content -Encoding ascii "$data\settings-1.toml"
$env:KEYWRIGHT_DATA = $data; $env:KEYWRIGHT_LOG = 'info'

function Get-Private($p) {
    (Get-Counter "\Process V2($($p.ProcessName):$($p.Id))\Working Set - Private").CounterSamples[0].CookedValue / 1MB
}
function Measure-Load($p, $seconds, $name) {
    $p.Refresh(); $cpu = $p.TotalProcessorTime.TotalMilliseconds; $t = [Diagnostics.Stopwatch]::StartNew()
    $quiet = $null
    if ($name -eq 'typing') {
        # About 100 WPM: letters and spaces, posted to this window only.
        $keys = 'THE AND FOR ARE '
        for ($i = 0; $t.Elapsed.TotalSeconds -lt $seconds; $i++) {
            $vk = [IntPtr][int]$keys[$i % $keys.Length]
            [Win.Api]::PostMessage($p.MainWindowHandle, 0x100, $vk, [IntPtr]1) | Out-Null
            [Win.Api]::PostMessage($p.MainWindowHandle, 0x101, $vk, [IntPtr]0xC0000001L) | Out-Null
            Start-Sleep -Milliseconds 110
        }
    } else {
        # Moving the mouse over the window redraws it, so the share of silent seconds is shown too.
        $last = $cpu; $silent = 0
        foreach ($i in 1..$seconds) {
            Start-Sleep 1; $p.Refresh(); $now = $p.TotalProcessorTime.TotalMilliseconds
            if ($now -eq $last) { $silent++ }; $last = $now
        }
        $quiet = "$silent of $seconds"
    }
    $p.Refresh()
    [pscustomobject]@{
        State = $name
        'CPU % of one core' = [math]::Round(($p.TotalProcessorTime.TotalMilliseconds - $cpu) / $t.ElapsedMilliseconds * 100, 2)
        'Seconds without any CPU' = $quiet
        'Private working set MB' = [math]::Round((Get-Private $p), 1)
        'Working set MB' = [math]::Round($p.WorkingSet64 / 1MB, 1)
        'Private bytes MB' = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
    }
}
function Wait-Window($p) { while (-not $p.MainWindowHandle) { Start-Sleep -Milliseconds 5; $p.Refresh() } }

"Executable: $([math]::Round((Get-Item $Exe).Length / 1MB, 2)) MB"
$p = $null
try {
    foreach ($run in 1..2) {
        $t = [Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process $Exe -PassThru
        Wait-Window $p
        "Run ${run}: window after $($t.ElapsedMilliseconds) ms"
        Start-Sleep 5
        if ($run -eq 2) {
            $rows = @(Measure-Load $p 12 'idle')
            # F6 starts a test, because a key with Ctrl cannot be posted to a window.
            [Win.Api]::PostMessage($p.MainWindowHandle, 0x100, [IntPtr]0x75, [IntPtr]1) | Out-Null
            Start-Sleep 1
            $rows += Measure-Load $p 15 'typing'
            $rows | Format-Table -AutoSize | Out-String
        }
        $p.CloseMainWindow() | Out-Null
        if (-not $p.WaitForExit(5000)) { 'Did not close within 5 s'; Stop-Process -Id $p.Id }
    }
    if (Test-Path "$data\keywright.log") { Select-String -Path "$data\keywright.log" -Pattern 'ready after.*|ERROR.*' | ForEach-Object { $_.Matches[0].Value } }
} finally {
    if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id }
    Remove-Item -Recurse -Force $data
}
