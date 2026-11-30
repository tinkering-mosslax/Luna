# Removes Luna. Your settings in %APPDATA%\luna are kept unless you pass -RemoveSettings.
param([switch]$RemoveSettings)
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Luna'
Get-Process Luna -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Luna' -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'Luna' -ErrorAction SilentlyContinue
schtasks /Delete /TN 'Luna' /F 2>$null | Out-Null   # the sign-in task
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna.lnk') -ErrorAction SilentlyContinue
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveSettings) { Remove-Item (Join-Path $env:APPDATA 'luna') -Recurse -Force -ErrorAction SilentlyContinue }
Write-Host "Luna removed."
