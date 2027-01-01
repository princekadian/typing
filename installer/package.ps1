# Creates dist/ with the executable, portable ZIP, installer and checksums. Run after
# `cargo build --release` and `cargo about generate about.hbs -o THIRD_PARTY.html`.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
New-Item -ItemType Directory -Force dist | Out-Null

$portable = "dist/Keywright-$version-portable"
New-Item -ItemType Directory -Force $portable | Out-Null
Copy-Item target/release/keywright.exe, README.md, LICENSE, THIRD_PARTY.html $portable
'Keywright stores its data in the "data" folder beside this file. Delete this file to use the normal location.' |
    Set-Content "$portable/portable.txt"
Compress-Archive -Force $portable "$portable.zip"
Remove-Item -Recurse $portable

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    choco install innosetup -y --no-progress
    if ($LASTEXITCODE) { throw 'Inno Setup could not be installed' }
    $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
}
& $iscc /Qp "/DAppVersion=$version" installer/keywright.iss
if ($LASTEXITCODE) { throw 'The installer could not be built' }

Get-ChildItem dist -File -Include *.exe, *.zip -Recurse | ForEach-Object {
    "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)`n"
} | Set-Content -NoNewline dist/SHA256SUMS.txt
Get-ChildItem dist | Format-Table Name, Length
