# Removes Purrca. Your settings in %APPDATA%\purrca are kept unless you pass -RemoveSettings.
param([switch]$RemoveSettings)
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Purrca'
Get-Process Purrca -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Purrca' -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'Purrca' -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Purrca.lnk') -ErrorAction SilentlyContinue
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveSettings) { Remove-Item (Join-Path $env:APPDATA 'purrca') -Recurse -Force -ErrorAction SilentlyContinue }
Write-Host "Purrca removed."
