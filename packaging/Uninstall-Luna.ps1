# Removes Luna: the folder this file is in, and her shortcut and sign-in start when they
# point there. Your settings in %APPDATA%\luna are kept unless you pass -RemoveSettings;
# your to-do lists (Documents\Luna) and her web data are always kept.
param([switch]$RemoveSettings)
$dir = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$exe = Join-Path $dir 'Luna.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf) -or -not (Split-Path -Parent $dir)) {
    Write-Host "There's no Luna.exe in $dir, so nothing was removed."
    exit 1
}
# her data is never inside what's removed
$data = @((Join-Path $env:APPDATA 'luna'), (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Luna'), (Join-Path $env:LOCALAPPDATA 'dev.luna.desktop'))
foreach ($d in $data) {
    $d = [IO.Path]::GetFullPath($d).TrimEnd('\')
    if ($d -ieq $dir -or $d.StartsWith("$dir\", [StringComparison]::OrdinalIgnoreCase)) {
        Write-Host "$dir holds Luna's data ($d), so nothing was removed."
        exit 1
    }
}

# Does this start-up entry or shortcut start this copy of her (or one that's gone)?
function IsOurs([string]$target) {
    $target = $target.Trim().Trim('"')
    $target -and (($target -ieq $exe) -or -not (Test-Path -LiteralPath $target))
}

# Stop her (this copy), and wait until she has let go of her files
$running = @(Get-Process Luna -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $exe })
$running | Stop-Process -Force
$running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue

# Start with Windows: her sign-in task, and the older Run value
$ErrorActionPreference = 'Continue'   # schtasks writes to stderr when there's no task
$xml = (& schtasks.exe /Query /TN Luna /XML 2>$null) -join "`n"
if ($LASTEXITCODE -eq 0 -and $xml -match '<Command>([^<]*)</Command>' -and (IsOurs ([Net.WebUtility]::HtmlDecode($Matches[1])))) {
    & schtasks.exe /Delete /TN Luna /F 2>$null | Out-Null
}
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$value = (Get-ItemProperty -Path $run -Name 'Luna' -ErrorAction SilentlyContinue).Luna
if ($value -and (IsOurs ($value -replace '\s+--autostart\s*$', ''))) {
    Remove-ItemProperty -Path $run -Name 'Luna' -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'Luna' -ErrorAction SilentlyContinue
}
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna.lnk'
if ((Test-Path -LiteralPath $lnk) -and (IsOurs (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath)) {
    Remove-Item -LiteralPath $lnk -Force
}

# The folder itself (step out of it first: Windows won't remove the folder you're in).
# Directory.Delete removes links inside it without following them.
Set-Location -LiteralPath $env:USERPROFILE
[Environment]::CurrentDirectory = $env:USERPROFILE
try { [IO.Directory]::Delete($dir, $true) }
catch { Write-Host "Couldn't remove all of $dir ($($_.Exception.Message)). Close what's using it and run this again."; exit 1 }

if ($RemoveSettings) { Remove-Item (Join-Path $env:APPDATA 'luna') -Recurse -Force -ErrorAction SilentlyContinue }
Write-Host "Luna removed from $dir."
