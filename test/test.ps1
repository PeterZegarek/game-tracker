$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force out | Out-Null
function Installed { Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | ? DisplayName -match 'Game ?Tracker' | Select -First 1 }
function App { Get-ChildItem (Installed).InstallLocation -Filter *.exe | ? Name -ne 'uninstall.exe' | Select -First 1 }
function Check($what,$ok){ if($ok){"PASS $what"}else{"FAIL $what"; $script:failed=$true} }
$desk=[Environment]::GetFolderPath('Desktop')
"== normal install of 0.7.0"
Start-Process (Get-ChildItem v070\*.exe).FullName -ArgumentList '/S' -Wait
"$((Installed).DisplayName) $((Installed).DisplayVersion) in $((Installed).InstallLocation)"; $app=App; $name=$app.BaseName; "exe $($app.Name) $($app.Length)"
Check 'installed 0.7.0' ((Installed).DisplayVersion -eq '0.7.0')
Check 'desktop shortcut made' (@(Get-ChildItem $desk -Filter *Tracker*.lnk).Count -eq 1)
Get-ChildItem $desk -Filter *Tracker*.lnk | Remove-Item
$h070=(Get-FileHash $app.FullName).Hash
"== first run"
New-Item -ItemType Directory -Force "$env:APPDATA\GameTracker\config" | Out-Null
'{"platforms_asked":true,"steam_name":"keepme"}' | Set-Content "$env:APPDATA\GameTracker\config\config.json" -Encoding ascii
# The runner is an administrator, where WebView2 ignores the environment variable.
foreach($root in 'HKLM:','HKCU:'){ $k="$root\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"; New-Item $k -Force | Out-Null; Set-ItemProperty $k $app.Name '--remote-debugging-port=9222' }
Add-Type -AssemblyName System.Windows.Forms,System.Drawing,UIAutomationClient,UIAutomationTypes
function Shot($n){ $r=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bm=New-Object Drawing.Bitmap $r.Width,$r.Height; [Drawing.Graphics]::FromImage($bm).CopyFromScreen(0,0,0,0,$bm.Size); $bm.Save("$pwd\out\$n.png") }
# Presses Update through Windows' accessibility, if the debugging port isn't there.
function Press { for($i=0;$i -lt 20;$i++){ $w=[Windows.Automation.AutomationElement]::RootElement.FindFirst('Children',(New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ProcessIdProperty,(Get-Process $name | Select -First 1).Id)))
  if($w){ foreach($b in $w.FindAll('Descendants',(New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Button)))){ if($b.Current.Name -match '^(Update|Backs up)'){ "pressing: $($b.Current.Name)"; $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); return } } }; Start-Sleep 1 }; 'no Update button found' }
$docs=[Environment]::GetFolderPath('MyDocuments'); $db="$docs\GameTracker\games.sqlite"
Start-Process $app.FullName; Start-Sleep 12; Get-Process $name | % { $_.CloseMainWindow() | Out-Null }; Start-Sleep 4
Check 'closes' (-not (Get-Process $name -EA SilentlyContinue)); Check 'data file' (Test-Path $db)
python test/seed.py $db
$srv=Start-Process python -ArgumentList 'test/server.py','v071','0.7.1' -PassThru -RedirectStandardOutput out\server.txt
"== update"
Start-Process $app.FullName; Start-Sleep 8; Shot '0-screen'; node test/run.mjs click; if($LASTEXITCODE){ Press }; $t=Get-Date
for($i=0;$i -lt 60;$i++){ Start-Sleep 1; $n=Get-CimInstance Win32_Process -Filter "Name='$($app.Name)'" | ? CommandLine -match 'updated='; if($n){break} }
"reopened after $([int]((Get-Date)-$t).TotalSeconds) s: $($n.CommandLine)"
Check 'reopened by itself as 0.7.1' ($n.CommandLine -match '--updated=0\.7\.1')
node test/run.mjs after
Check 'one copy running' (@(Get-Process $name).Count -eq 1)
Check 'version in Windows' ((Installed).DisplayVersion -eq '0.7.1')
Check 'exe replaced' ((Get-FileHash (App).FullName).Hash -ne $h070)
Check 'deleted desktop shortcut stays deleted' (@(Get-ChildItem $desk -Filter *Tracker*.lnk).Count -eq 0)
Check 'start menu shortcut' (@(Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter *Tracker*.lnk).Count -ge 1)
$bk=@(Get-ChildItem "$docs\GameTracker\backups"); Check 'one backup' ($bk.Count -eq 1)
Check 'settings kept' ((Get-Content "$env:APPDATA\GameTracker\config\config.json" -Raw) -match 'keepme')
if($bk.Count){python test/show.py $db $bk[0].FullName}
Get-Content out\server.txt
$r=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bm=New-Object Drawing.Bitmap $r.Width,$r.Height; [Drawing.Graphics]::FromImage($bm).CopyFromScreen(0,0,0,0,$bm.Size); $bm.Save("$pwd\out\4-screen.png")
"== a second open copy blocks the update without harm"
Start-Process $app.FullName; Start-Sleep 6; $before=(Get-FileHash (App).FullName).Hash
$i=Start-Process (Get-ChildItem v070\*.exe).FullName -ArgumentList '/S','/UPDATE' -PassThru; Start-Sleep 70
Check 'installer says so and waits' ((Get-Process -Id $i.Id).MainWindowTitle -match 'Tracker'); "window: $((Get-Process -Id $i.Id).MainWindowTitle)"
Stop-Process -Id $i.Id; Check 'app untouched' ((Get-FileHash (App).FullName).Hash -eq $before)
"== normal install over it, closed"
Get-Process $name | Stop-Process; Start-Sleep 3; Start-Process (Get-ChildItem v071\*.exe).FullName -ArgumentList '/S' -Wait
Check 'reinstalled' ((Installed).DisplayVersion -eq '0.7.1' -and (App)); Check 'not opened' (-not (Get-Process $name -EA SilentlyContinue)); Check 'games still there' (Test-Path $db)
Stop-Process -Id $srv.Id
if($failed){exit 1}
