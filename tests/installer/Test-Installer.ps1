# Tests packaging\Install-Luna.ps1 and Uninstall-Luna.ps1 on Windows, case by case, in
# throwaway folders with a stand-in Luna.exe (a copy of ping.exe).
#   powershell -ExecutionPolicy Bypass -File tests\installer\Test-Installer.ps1
# Your own Start menu shortcut, sign-in task and Run value are saved first and put back
# afterwards. A running Luna is stopped first (so the installer can only ever find the
# throwaway copies) and started again at the end.
# Your data (%APPDATA%\luna, Documents\Luna) is only looked at, never written.
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$tmp = Join-Path $env:TEMP "luna-installer-test-$PID"
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna.lnk'
$shell = New-Object -ComObject WScript.Shell
$results = New-Object System.Collections.Generic.List[string]
function Check([string]$name, [bool]$ok, $got) { $results.Add("$(if ($ok) { 'PASS' } else { 'FAIL' }) $name$(if (-not $ok) { " :: $got" })") }

function Schtasks([string[]]$a) { $ErrorActionPreference = 'Continue'; $o = (& schtasks.exe @a 2>$null) -join "`n"; if ($LASTEXITCODE -eq 0) { $o } }
function TaskCommand { $x = Schtasks '/Query', '/TN', 'Luna', '/XML'; if ($x -match '<Command>([^<]*)</Command>') { [Net.WebUtility]::HtmlDecode($Matches[1]).Trim('"') } }
function SetTask([string]$exe) {
    # the same task Luna makes for herself (config.rs: logon_task_xml)
    $user = "$env:USERDOMAIN\$env:USERNAME"
    $xml = @"
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>$user</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>$user</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings><Enabled>false</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>"$([Net.WebUtility]::HtmlEncode($exe))"</Command><Arguments>--autostart</Arguments></Exec></Actions>
</Task>
"@
    $f = Join-Path $tmp 'task.xml'
    [IO.File]::WriteAllText($f, $xml, [Text.Encoding]::Unicode)
    if ($null -eq (Schtasks '/Create', '/TN', 'Luna', '/XML', $f, '/F')) { throw "couldn't make the test task" }
}
function NoTask { Schtasks '/Delete', '/TN', 'Luna', '/F' | Out-Null }
function RunValue { (Get-ItemProperty -Path $runKey -Name 'Luna' -ErrorAction SilentlyContinue).Luna }
function ShortcutTarget { if (Test-Path -LiteralPath $lnk) { $shell.CreateShortcut($lnk).TargetPath } }
function PointShortcut([string]$exe) { $s = $shell.CreateShortcut($lnk); $s.TargetPath = $exe; $s.Save() }
function Hash([string]$f) { (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash }
function StopFakes { Get-Process Luna -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$tmp\*" } | Stop-Process -Force }
# Run a script in its own Windows PowerShell 5.1, the way "Run with PowerShell" does;
# $local stands in for %LOCALAPPDATA% so a fresh install lands in the throwaway folder
function Invoke([string]$script, [string[]]$arguments = @()) {
    # only throwaway copies may be found: never run the installer while a real Luna is around
    $real = @(Get-Process Luna -ErrorAction SilentlyContinue | Where-Object { $_.Path -notlike "$tmp\*" })
    if ($real.Count) { throw "a Luna outside the test folders is running ($($real[0].Path)): stopping the test" }
    $ErrorActionPreference = 'Continue'   # (its error lines are output to look at, not to stop on)
    $env:LOCALAPPDATA = $local
    try { $out = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @arguments 2>&1 | Out-String }
    finally { $env:LOCALAPPDATA = $realLocal }
    Start-Sleep -Milliseconds 300
    StopFakes
    [pscustomobject]@{ Out = $out; Code = $LASTEXITCODE }
}
# A release as it is unzipped: the stand-in Luna.exe and the real scripts
function Release([string]$dir) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item "$env:WINDIR\System32\PING.EXE" (Join-Path $dir 'Luna.exe')
    Set-Content -LiteralPath (Join-Path $dir 'WebView2Loader.dll') -Value 'new loader'
    Set-Content -LiteralPath (Join-Path $dir 'README.txt') -Value 'new readme'
    Set-Content -LiteralPath (Join-Path $dir 'Manrope-OFL.txt') -Value 'licence'
    Copy-Item (Join-Path $repo 'packaging\Install-Luna.ps1'), (Join-Path $repo 'packaging\Uninstall-Luna.ps1') $dir
    # marked as downloaded, as a zip from the internet unzips
    Get-ChildItem -LiteralPath $dir -File | ForEach-Object { Set-Content -LiteralPath $_.FullName -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3" }
}
# An older install in a folder of your own, with your own files beside her
function OldInstall([string]$dir) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item "$env:WINDIR\System32\HOSTNAME.EXE" (Join-Path $dir 'Luna.exe')
    Set-Content -LiteralPath (Join-Path $dir 'WebView2Loader.dll') -Value 'old loader'
    Copy-Item (Join-Path $repo 'packaging\Uninstall-Luna.ps1') $dir
    Set-Content -LiteralPath (Join-Path $dir 'my-notes.txt') -Value 'mine'
}

# ---- save what's yours
$realLocal = $env:LOCALAPPDATA
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$local = Join-Path $tmp 'LocalAppData'
New-Item -ItemType Directory -Force -Path $local | Out-Null
$saved = @{
    Task = Schtasks '/Query', '/TN', 'Luna', '/XML'
    Run = RunValue
    Approved = (Get-ItemProperty -Path $approvedKey -Name 'Luna' -ErrorAction SilentlyContinue).Luna
    Shortcut = $(if (Test-Path -LiteralPath $lnk) { $b = Join-Path $tmp 'Luna.lnk.saved'; Copy-Item -LiteralPath $lnk $b; $b })
    Luna = Get-Process Luna -ErrorAction SilentlyContinue | Where-Object { $_.Path } | Select-Object -First 1 -ExpandProperty Path
}
# stop your Luna, so the installer runs below can't find her (she's started again at the end)
$mine = @(Get-Process Luna -ErrorAction SilentlyContinue)
$mine | Stop-Process -Force
$mine | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
$dataBefore = @((Join-Path $env:APPDATA 'luna'), (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Luna')) | ForEach-Object { "$_=$(Test-Path -LiteralPath $_)" }

try {
    $rel = Join-Path $tmp 'release'
    Release $rel

    # ---- 1. a fresh install: nothing of hers anywhere
    NoTask; Remove-ItemProperty -Path $runKey -Name 'Luna' -ErrorAction SilentlyContinue; Remove-Item -LiteralPath $lnk -ErrorAction SilentlyContinue
    $r = Invoke (Join-Path $rel 'Install-Luna.ps1')
    $fresh = Join-Path $local 'Programs\Luna'
    Check 'fresh: goes to %LOCALAPPDATA%\Programs\Luna, and says why' ($r.Code -eq 0 -and $r.Out -match [regex]::Escape("Installing Luna in $fresh") -and $r.Out -match "isn't installed anywhere") $r.Out
    $shipped = @('Luna.exe', 'WebView2Loader.dll', 'README.txt', 'Manrope-OFL.txt', 'Install-Luna.ps1', 'Uninstall-Luna.ps1')
    Check 'fresh: every shipped file is there' (@($shipped | Where-Object { -not (Test-Path (Join-Path $fresh $_)) }).Count -eq 0) (Get-ChildItem $fresh -ErrorAction SilentlyContinue | ForEach-Object Name)
    Check 'fresh: Start menu shortcut points there' ((ShortcutTarget) -ieq (Join-Path $fresh 'Luna.exe')) (ShortcutTarget)
    Check 'fresh: the Run value starts her (until she makes her task)' ((RunValue) -eq "`"$(Join-Path $fresh 'Luna.exe')`" --autostart") (RunValue)
    Check 'fresh: files are unblocked' (@($shipped | Where-Object { Get-Item -LiteralPath (Join-Path $fresh $_) -Stream Zone.Identifier -ErrorAction SilentlyContinue }).Count -eq 0) 'a Zone.Identifier is still there'

    # ---- 2. an update of an install in a folder of your own, found by her sign-in task
    $custom = Join-Path $tmp 'My Folder\Luna & co\app'
    OldInstall $custom
    SetTask (Join-Path $custom 'Luna.exe')
    New-ItemProperty -Path $runKey -Name 'Luna' -Value "`"$(Join-Path $fresh 'Luna.exe')`" --autostart" -PropertyType String -Force | Out-Null
    PointShortcut (Join-Path $fresh 'Luna.exe')
    $notes = Hash (Join-Path $custom 'my-notes.txt')
    $r = Invoke (Join-Path $rel 'Install-Luna.ps1')
    Check 'custom: found through her sign-in task, and says so' ($r.Code -eq 0 -and $r.Out -match [regex]::Escape("Updating Luna in $custom") -and $r.Out -match 'sign-in task') $r.Out
    Check 'custom: Luna.exe and the loader replaced by the release' ((Hash (Join-Path $custom 'Luna.exe')) -eq (Hash (Join-Path $rel 'Luna.exe')) -and (Get-Content (Join-Path $custom 'WebView2Loader.dll')) -eq 'new loader') 'old files left'
    Check 'custom: your own files untouched' ((Hash (Join-Path $custom 'my-notes.txt')) -eq $notes) 'my-notes.txt changed'
    Check 'custom: Start menu shortcut now points at your folder' ((ShortcutTarget) -ieq (Join-Path $custom 'Luna.exe')) (ShortcutTarget)
    Check 'custom: the task exists, so the stale Run value is gone' ($null -eq (RunValue)) (RunValue)
    Check 'custom: her task is left for her to keep' ((TaskCommand) -ieq (Join-Path $custom 'Luna.exe')) (TaskCommand)
    Check 'custom: Programs\Luna not touched again' ((Hash (Join-Path $fresh 'Luna.exe')) -eq (Hash (Join-Path $rel 'Luna.exe'))) 'changed'

    # ---- 2b. found by the shortcut, then by the running process (no task); a stale task is skipped
    $byLink = Join-Path $tmp 'by-link'
    OldInstall $byLink
    SetTask (Join-Path $tmp 'gone\Luna.exe')
    PointShortcut (Join-Path $byLink 'Luna.exe')
    $r = Invoke (Join-Path $rel 'Install-Luna.ps1')
    Check 'shortcut: a task whose folder is gone is skipped; the shortcut finds her' ($r.Out -match [regex]::Escape("Updating Luna in $byLink") -and $r.Out -match 'shortcut') $r.Out
    NoTask
    $byRun = Join-Path $tmp 'by-process'
    OldInstall $byRun
    Copy-Item "$env:WINDIR\System32\PING.EXE" (Join-Path $byRun 'Luna.exe') -Force
    Remove-Item -LiteralPath $lnk
    Start-Process -FilePath (Join-Path $byRun 'Luna.exe') -ArgumentList '-n', '30', '127.0.0.1' -WindowStyle Hidden
    Start-Sleep -Milliseconds 500
    $r = Invoke (Join-Path $rel 'Install-Luna.ps1')
    Check 'process: with no task or shortcut, the running copy finds her' ($r.Out -match [regex]::Escape("Updating Luna in $byRun") -and $r.Out -match 'running') $r.Out
    Check 'process: an update with no task adds no Run value (Start with Windows stays off)' ($null -eq (RunValue)) (RunValue)

    # ---- 2c. -InstallDir wins, and makes a new folder for a fresh install
    $chosen = Join-Path $tmp 'chosen'
    SetTask (Join-Path $custom 'Luna.exe')
    $r = Invoke (Join-Path $rel 'Install-Luna.ps1') '-InstallDir', $chosen
    Check '-InstallDir: used over her task, and says so' ($r.Out -match [regex]::Escape("Installing Luna in $chosen") -and $r.Out -match '-InstallDir' -and (Test-Path (Join-Path $chosen 'Luna.exe'))) $r.Out

    # ---- 3. run from inside the install folder (unzipped over it)
    $over = Join-Path $tmp 'unzipped-over'
    Release $over
    Set-Content -LiteralPath (Join-Path $over 'my-notes.txt') -Value 'mine'
    SetTask (Join-Path $over 'Luna.exe')
    PointShortcut (Join-Path $fresh 'Luna.exe')
    $before = Get-ChildItem -LiteralPath $over -File | ForEach-Object { "$($_.Name)=$(Hash $_.FullName)" }
    $r = Invoke (Join-Path $over 'Install-Luna.ps1')
    $after = Get-ChildItem -LiteralPath $over -File | ForEach-Object { "$($_.Name)=$(Hash $_.FullName)" }
    Check 'in place: nothing copied onto itself, every file as it was' ($r.Code -eq 0 -and $r.Out -match 'no files to copy' -and -not (Compare-Object $before $after)) $r.Out
    Check 'in place: the shortcut is fixed to point there' ((ShortcutTarget) -ieq (Join-Path $over 'Luna.exe')) (ShortcutTarget)

    # ---- 4. uninstall: the folder it's in, and only what points there
    $r = Invoke (Join-Path $custom 'Uninstall-Luna.ps1')
    Check 'uninstall: her own folder is gone' ($r.Code -eq 0 -and -not (Test-Path -LiteralPath $custom)) $r.Out
    Check 'uninstall: her task (pointing there) is removed' ($null -eq (TaskCommand)) (TaskCommand)
    Check "uninstall: a shortcut to another copy is kept" ((ShortcutTarget) -ieq (Join-Path $over 'Luna.exe')) (ShortcutTarget)
    Check 'uninstall: other copies untouched' ((Test-Path (Join-Path $over 'Luna.exe')) -and (Test-Path (Join-Path $fresh 'Luna.exe'))) 'a copy went'
    $stray = Join-Path $tmp 'no-luna-here'
    New-Item -ItemType Directory -Force -Path $stray | Out-Null
    Copy-Item (Join-Path $repo 'packaging\Uninstall-Luna.ps1') $stray
    Set-Content -LiteralPath (Join-Path $stray 'keep.txt') -Value 'mine'
    $r = Invoke (Join-Path $stray 'Uninstall-Luna.ps1')
    Check 'uninstall: refuses a folder without Luna.exe' ($r.Code -ne 0 -and (Test-Path (Join-Path $stray 'keep.txt'))) $r.Out
    $r = Invoke (Join-Path $over 'Uninstall-Luna.ps1')
    Check 'uninstall: removes the shortcut that pointed at it' (-not (Test-Path -LiteralPath $lnk) -and -not (Test-Path -LiteralPath $over)) (ShortcutTarget)

    $dataAfter = @((Join-Path $env:APPDATA 'luna'), (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Luna')) | ForEach-Object { "$_=$(Test-Path -LiteralPath $_)" }
    Check 'her data folders are as they were' (-not (Compare-Object $dataBefore $dataAfter)) ($dataAfter -join ', ')
}
finally {
    # ---- put back what's yours
    StopFakes
    NoTask
    if ($saved.Task) { $f = Join-Path $tmp 'saved-task.xml'; [IO.File]::WriteAllText($f, $saved.Task, [Text.Encoding]::Unicode); Schtasks '/Create', '/TN', 'Luna', '/XML', $f, '/F' | Out-Null }
    if ($saved.Run) { New-ItemProperty -Path $runKey -Name 'Luna' -Value $saved.Run -PropertyType String -Force | Out-Null }
    else { Remove-ItemProperty -Path $runKey -Name 'Luna' -ErrorAction SilentlyContinue }
    if ($saved.Approved) { New-ItemProperty -Path $approvedKey -Name 'Luna' -Value $saved.Approved -PropertyType Binary -Force | Out-Null }
    if ($saved.Shortcut) { Copy-Item -LiteralPath $saved.Shortcut $lnk -Force } else { Remove-Item -LiteralPath $lnk -ErrorAction SilentlyContinue }
    Set-Location -LiteralPath $env:USERPROFILE
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    if ($saved.Luna -and (Test-Path -LiteralPath $saved.Luna)) { Start-Process -FilePath $saved.Luna -ArgumentList '--autostart' }
}
$results | ForEach-Object { Write-Host $_ }
if ($results | Where-Object { $_ -like 'FAIL*' }) { Write-Host 'SOME FAILED'; exit 1 } else { Write-Host 'ALL PASS' }
