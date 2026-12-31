# Checks, release build and installer, as CI runs them. Run from a Windows x64 checkout with
# Rust stable, the Visual Studio C++ build tools (with the Windows SDK) and NSIS 3.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

# A script block, not $args: PowerShell drops a bare `--` from function arguments.
function Invoke-Checked([scriptblock]$Command) {
    & $Command
    if ($LASTEXITCODE -ne 0) { throw "$Command failed with exit code $LASTEXITCODE" }
}

Invoke-Checked { cargo fmt --all -- --check }
Invoke-Checked { cargo clippy --workspace --all-targets --all-features --locked -- -D warnings }
Invoke-Checked { cargo test --workspace --all-features --locked }
Invoke-Checked { cargo build --release --locked -p lastclick }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$exe = Resolve-Path target/release/lastclick.exe
$dist = New-Item target/dist -ItemType Directory -Force

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis -and (Test-Path "${env:ProgramFiles(x86)}\NSIS\makensis.exe")) { $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
if (-not $makensis) { throw 'makensis not found. Install NSIS 3 (winget install NSIS.NSIS).' }
$setup = Join-Path $dist "Lastclick-$version-x64-setup.exe"
Invoke-Checked { & $makensis /V2 "/DVERSION=$version" "/DEXE=$exe" "/DOUT=$setup" installer/lastclick.nsi }

$portable = Join-Path $dist "Lastclick-$version-x64-portable.zip"
Compress-Archive -Force -DestinationPath $portable -Path $exe, LICENSE, THIRD_PARTY_NOTICES.md, licenses/GPUI-LICENSE.txt
Get-ChildItem $dist | ForEach-Object { Write-Host ("{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB)) }
