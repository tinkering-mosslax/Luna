# Installs Luna for the current user (no admin needed).
#   Right-click this file > "Run with PowerShell"
#   or: powershell -ExecutionPolicy Bypass -File .\Install-Luna.ps1
$ErrorActionPreference = 'Stop'
$src  = Split-Path -Parent $MyInvocation.MyCommand.Path
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Luna'

Write-Host "Installing Luna to $dest ..."
# Replace the earlier "Purrca" build if it's installed.
Get-Process Purrca -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Purrca' -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Purrca.lnk') -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:LOCALAPPDATA 'Programs\Purrca') -Recurse -Force -ErrorAction SilentlyContinue
Get-Process Luna -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item (Join-Path $src 'Luna.exe'), (Join-Path $src 'WebView2Loader.dll') $dest -Force
Copy-Item (Join-Path $src 'Uninstall-Luna.ps1') $dest -Force
Get-ChildItem $dest | Unblock-File   # remove the "downloaded from the internet" flag

# Start menu shortcut
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna.lnk'
$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = Join-Path $dest 'Luna.exe'
$s.WorkingDirectory = $dest
$s.Description = 'Luna - desktop cat for Claude Code and Pi'
$s.Save()

# Start automatically when you sign in to Windows (turn off any time in the tray menu or Settings)
$exe = Join-Path $dest 'Luna.exe'
# (--autostart: started by Windows, she just greets you; Luna moves this to a quicker logon
# task of her own the first time she runs)
New-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Luna' -Value "`"$exe`" --autostart" -PropertyType String -Force | Out-Null
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'Luna' -ErrorAction SilentlyContinue

Start-Process $exe
Write-Host ""
Write-Host "Done! Look for the fluffy cat near the bottom-right of your screen."
Write-Host "Click it to chat. Right-click the tray icon (near the clock) for options."
Write-Host "Luna will start automatically every time you sign in to Windows."
