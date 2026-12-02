# Installs Luna for you (no admin needed), or updates her in the folder she's already in.
#   Right-click this file > "Run with PowerShell"
#   or: powershell -ExecutionPolicy Bypass -File .\Install-Luna.ps1 [-InstallDir <folder>]
# Only the files below are written; nothing else in her folder, and none of her data
# (%APPDATA%\luna, Documents\Luna, %LOCALAPPDATA%\dev.luna.desktop), is touched.
param([string]$InstallDir)
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot

# What a release ships: the only files this copies, unblocks or replaces
$files = @('Luna.exe', 'WebView2Loader.dll', 'README.txt', 'Install-Luna.ps1', 'Uninstall-Luna.ps1') +
    @(Get-ChildItem -LiteralPath $src -Filter '*-OFL.txt' | ForEach-Object { $_.Name })
foreach ($f in $files) {
    if (-not (Test-Path -LiteralPath (Join-Path $src $f) -PathType Leaf)) {
        throw "$f is missing. Run Install-Luna.ps1 from the unzipped Luna folder."
    }
}

function Full([string]$path) { [IO.Path]::GetFullPath($path).TrimEnd('\') }
function HasLuna([string]$dir) { $dir -and (Test-Path -LiteralPath (Join-Path $dir 'Luna.exe') -PathType Leaf) }
function FolderOf([string]$exe) { if ($exe) { Split-Path -Parent $exe.Trim('"') } }

# The program her sign-in task starts ("" when there's no task)
function TaskCommand {
    $ErrorActionPreference = 'Continue'   # schtasks writes to stderr when there's no task
    $xml = (& schtasks.exe /Query /TN Luna /XML 2>$null) -join "`n"
    if ($LASTEXITCODE -ne 0) { return '' }
    if ($xml -match '<Command>([^<]*)</Command>') { return [Net.WebUtility]::HtmlDecode($Matches[1]).Trim('"') }
    ''
}
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna.lnk'
$shell = New-Object -ComObject WScript.Shell
$taskExe = TaskCommand

# Where she is: the first of these whose folder still has Luna.exe
if ($InstallDir) {
    $dest, $why = (Full $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDir)), 'you chose it with -InstallDir'
} else {
    $running = Get-Process Luna -ErrorAction SilentlyContinue | Where-Object { $_.Path } | Select-Object -First 1
    $candidates = @(
        @{ Dir = FolderOf $taskExe; Why = 'her sign-in task starts her from there' },
        @{ Dir = $(if (Test-Path -LiteralPath $lnk) { FolderOf $shell.CreateShortcut($lnk).TargetPath }); Why = 'her Start menu shortcut points there' },
        @{ Dir = $(if ($running) { FolderOf $running.Path }); Why = "she's running from there" }
    )
    $dest, $why = (Full (Join-Path $env:LOCALAPPDATA 'Programs\Luna')), "she isn't installed anywhere yet"
    foreach ($c in $candidates) {
        if (HasLuna $c.Dir) { $dest, $why = (Full $c.Dir), $c.Why; break }
    }
}
$update = HasLuna $dest
$inPlace = (Full $src) -ieq $dest
Write-Host "$(if ($update) { 'Updating' } else { 'Installing' }) Luna in $dest"
Write-Host "  ($why)"

# The earlier "Purrca" build, if it's still around
Get-Process Purrca -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Purrca' -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Purrca.lnk') -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:LOCALAPPDATA 'Programs\Purrca') -Recurse -Force -ErrorAction SilentlyContinue

# Stop her, and wait until she has let go of her files
$running = @(Get-Process Luna -ErrorAction SilentlyContinue)
$running | Stop-Process -Force
$running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue

if ($inPlace) {
    Write-Host '  (already unzipped there: no files to copy)'
} else {
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    foreach ($f in $files) {
        # a file can stay locked a moment after she stops
        for ($try = 1; ; $try++) {
            try { Copy-Item -LiteralPath (Join-Path $src $f) -Destination (Join-Path $dest $f) -Force; break }
            catch { if ($try -ge 5) { throw }; Start-Sleep -Milliseconds 400 }
        }
    }
}
# drop the "downloaded from the internet" mark from her files (and only hers)
foreach ($f in $files) { Unblock-File -LiteralPath (Join-Path $dest $f) }
$exe = Join-Path $dest 'Luna.exe'

# Start menu shortcut, pointing at this folder
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $exe
$s.WorkingDirectory = $dest
$s.Description = 'Luna - desktop cat for Claude Code and Pi'
$s.Save()

# Start with Windows. Luna keeps a sign-in task of her own (and points it at wherever she
# starts from), so the Run value is only a first-install stand-in until she makes it.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ($taskExe) {
    Remove-ItemProperty -Path $run -Name 'Luna' -ErrorAction SilentlyContinue
} elseif (-not $update) {
    # (--autostart: started by Windows, she just greets you)
    New-ItemProperty -Path $run -Name 'Luna' -Value "`"$exe`" --autostart" -PropertyType String -Force | Out-Null
    Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -Name 'Luna' -ErrorAction SilentlyContinue
}
# (an update without a task: you turned "Start with Windows" off, so it stays off)

Start-Process -FilePath $exe -WorkingDirectory $dest
Write-Host ''
if ($update) {
    Write-Host 'Done. Luna is updated and back on your screen.'
} else {
    Write-Host 'Done! Look for the fluffy cat near the bottom-right of your screen.'
    Write-Host 'Click her to chat. Right-click the tray icon (near the clock) for options.'
    Write-Host 'She starts by herself whenever you sign in to Windows.'
}
