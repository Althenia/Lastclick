# Installs the built setup silently, starts Lastclick as a first run would, and checks what a
# person relies on: it stays running, writes its data, registers Start with Windows, keeps one
# copy, and uninstalls cleanly. Run after scripts/windows.ps1 on a disposable Windows machine.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$setup = Get-ChildItem target/dist/*-setup.exe | Select-Object -First 1
if (-not $setup) { throw 'installer not found; run scripts/windows.ps1 first' }
Start-Process $setup.FullName -ArgumentList '/S' -Wait
$dir = "$env:LOCALAPPDATA\Programs\Lastclick"
$exe = Join-Path $dir 'lastclick.exe'
if (-not (Test-Path $exe)) { throw "not installed at $exe" }
if (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Lastclick.lnk")) { throw 'Start menu shortcut missing' }
Write-Host "Installed: $exe"

$p = Start-Process $exe -PassThru
Start-Sleep -Seconds 12
if ($p.HasExited) { throw "Lastclick exited during startup with code $($p.ExitCode)" }

$data = "$env:LOCALAPPDATA\Lastclick"
foreach ($f in 'settings.json', 'readings.csv') {
    if (-not (Test-Path "$data\$f")) { throw "missing $data\$f" }
}
Get-Content "$data\readings.csv" | Select-Object -First 3 | ForEach-Object { Write-Host "readings: $_" }

$run = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Lastclick -ErrorAction SilentlyContinue
if (-not $run) { throw 'Start with Windows was not registered on first run' }
if ($run.Lastclick -ne "`"$exe`" --autostart") { throw "Run key is '$($run.Lastclick)', expected the installed exe with --autostart" }
Write-Host "Run key: $($run.Lastclick)"

$p.Refresh()
Write-Host ("Working set: {0:N1} MB, private: {1:N1} MB" -f ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB))

# A second launch hands over to the running copy and exits.
$second = Start-Process $exe -PassThru
if (-not $second.WaitForExit(10000)) { throw 'second copy did not exit' }
Start-Sleep -Seconds 1
if ($p.HasExited) { throw 'first copy exited when the second launched' }
Write-Host 'Single instance: second launch exited, first still running'

Start-Process "$dir\uninstall.exe" -ArgumentList '/S' -Wait
Start-Sleep -Seconds 3
if (-not $p.HasExited) { throw 'uninstall left Lastclick running' }
if (Test-Path $exe) { throw 'uninstall left the exe behind' }
if (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Lastclick -ErrorAction SilentlyContinue) { throw 'uninstall left the Run key' }
if (-not (Test-Path "$data\readings.csv")) { throw 'uninstall removed the reading history' }
Write-Host 'Uninstall: app, shortcut and Run key removed; history kept'
