# Installs, moves, updates and uninstalls the app the way people do, and stops
# the release if any of it goes wrong. Run by the Windows installer workflow, on
# a machine that's thrown away afterwards. Don't run it on your own PC.
#   pwsh installer/test.ps1 <new setup.exe> <older setup.exe>
param([string]$New, [string]$Old)
$ErrorActionPreference = 'Stop'
$exe = 'game-tracker.exe'
$usual = "$env:LOCALAPPDATA\Programs\GameTracker"
$box = Join-Path $env:RUNNER_TEMP 'install test'
New-Item -ItemType Directory $box | Out-Null

function Entry { Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -match 'Game ?Tracker' }
function Run($file, $options) {
    # One string, as the installer wants the folder last and without quotes.
    $p = Start-Process $file -ArgumentList $options -PassThru
    if (-not $p.WaitForExit(120000)) { $p.Kill(); throw "$file $options never finished" }
}
function Check($what, $ok) { if ($ok) { "PASS $what" } else { "FAIL $what"; $script:failed = $true } }
function In($folder) { @(Entry).Count -eq 1 -and (Entry).InstallLocation -eq $folder -and (Test-Path "$folder\$exe") }
function Uninstall { Run "$((Entry).InstallLocation)\uninstall.exe" '/S'; for ($i = 0; $i -lt 40 -and (Entry); $i++) { Start-Sleep -Milliseconds 500 }; Start-Sleep 2 }

Run $Old '/S'
Check 'the older version installs in the usual folder' (In $usual)
$oldFile = (Get-FileHash "$usual\$exe").Hash
Run $New '/S'
Check 'the new one replaces it there' ((In $usual) -and (Get-FileHash "$usual\$exe").Hash -ne $oldFile)

$full = "$box\Has things"
New-Item -ItemType Directory "$full\assets" | Out-Null
'mine' | Set-Content "$full\photo.txt"; 'mine' | Set-Content "$full\assets\more.txt"
Run $New "/S /D=$full"
Check 'gets its own folder inside one with other things' (In "$full\GameTracker")
Check 'and leaves the usual folder' (-not (Test-Path $usual))

$fresh = "$box\New folder"
Run $New "/S /D=$fresh"
Check 'moves to a new folder' (In $fresh)
Check 'and leaves the last one' (-not (Test-Path "$full\GameTracker"))

'mine' | Set-Content "$fresh\notes.txt"
'old' | Set-Content "$fresh\$exe"
Run $New '/S /UPDATE'
Check 'an update stays in the chosen folder' ((In $fresh) -and (Get-Item "$fresh\$exe").Length -gt 1MB)
Check 'and the usual folder stays gone' (-not (Test-Path $usual))
Start-Sleep 5
Check 'and it opens again' (@(Get-Process game-tracker -ErrorAction SilentlyContinue).Count -eq 1)
Get-Process game-tracker -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 3

Uninstall
Check 'uninstalling keeps your file next to the app' ((Test-Path "$fresh\notes.txt") -and -not (Entry) -and -not (Test-Path "$fresh\$exe") -and -not (Test-Path "$fresh\uninstall.exe"))

# Up to 0.8.4, uninstalling emptied the whole folder.
Run $Old "/S /D=$full"
Check 'the older version sits among other things' (In $full)
# notes.txt is still in the other one, so the app gets its own folder there.
Run $New "/S /D=$fresh"
Check 'moving it away keeps them' ((In "$fresh\GameTracker") -and (Test-Path "$full\photo.txt") -and -not (Test-Path "$full\$exe"))

Uninstall
Check 'uninstalling removes the app' (-not (Entry) -and -not (Test-Path "$fresh\GameTracker"))
Check 'and keeps files that are not its own' ((Test-Path "$fresh\notes.txt") -and (Test-Path "$full\photo.txt") -and (Test-Path "$full\assets\more.txt"))
Run $New '/S'
Check 'installs in the usual folder again' (In $usual)
Uninstall
Check 'and leaves no folder behind' (-not (Entry) -and -not (Test-Path $usual))
if ($failed) { exit 1 }
