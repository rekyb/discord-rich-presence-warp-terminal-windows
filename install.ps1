<#
.SYNOPSIS
  Build and set up Warp Discord Rich Presence on Windows.
.EXAMPLE
  .\install.ps1 -ClientId 123456789012345678 -ProfileHook -Autostart
.EXAMPLE
  .\install.ps1 -Autostart      # rebuild and reuse the ID from the existing shortcut
.EXAMPLE
  .\install.ps1 -Uninstall
#>
param(
    [string]$ClientId,      # Discord Application ID (needed for -Autostart; reused from the shortcut if omitted)
    [switch]$ProfileHook,   # add the status writer to your PowerShell profile
    [switch]$Autostart,     # build, start at login (Startup folder shortcut) and start now
    [switch]$Uninstall      # remove this checkout's profile line and Startup shortcut, and .venv
)
$ErrorActionPreference = 'Stop'
$repo     = $PSScriptRoot
$exe      = Join-Path $repo 'target\release\warp-rpc.exe'
$hook     = Join-Path $repo 'shell\warp_rpc.ps1'
$hookLine = ". `"$hook`"  # warp-discord-presence"
$shortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'Warp Discord Presence.lnk'
$log      = Join-Path $env:LOCALAPPDATA 'warp_rpc\warp_rpc.log'
$utf8     = New-Object System.Text.UTF8Encoding($true)
# Both Windows PowerShell 5.1 and pwsh 7 profiles, so the hook works in whichever Warp launches
$docs     = [Environment]::GetFolderPath('MyDocuments')
$profiles = @(
    (Join-Path $docs 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1'),
    (Join-Path $docs 'PowerShell\Microsoft.PowerShell_profile.ps1')
)

# Stops warp-rpc.exe and any old Python instance (pythonw running the retired script).
function Stop-Presence {
    $procs = @(Get-Process -Name 'warp-rpc' -ErrorAction SilentlyContinue)
    $procs | Stop-Process -Force
    Get-CimInstance Win32_Process -Filter "Name='pythonw.exe'" |
        Where-Object { $_.CommandLine -like '*warp_discord_presence.py*' } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force; $procs += Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    # Let them exit so the exe and .venv are not locked
    if ($procs) { $procs | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue }
}

# True for a marked hook line that dot-sources $Script (case-insensitive). Lines for another
# copy, such as the installer's in %LOCALAPPDATA%\Programs, don't match.
function Test-OwnHookLine([string]$Line, [string]$Script) {
    ($Line -match '# warp-discord-presence\s*$') -and
        $Line.ToLowerInvariant().Contains(('"' + $Script + '"').ToLowerInvariant())
}

if ($Uninstall) {
    foreach ($p in $profiles) {
        if (Test-Path $p) {
            $lines = @(Get-Content -Encoding UTF8 $p)
            $kept = @($lines | Where-Object { -not (Test-OwnHookLine $_ $hook) })
            if ($kept.Count -ne $lines.Count) { [IO.File]::WriteAllLines($p, [string[]]$kept, $utf8) }
        }
    }
    # Only this checkout's shortcut; the installer's points at its own copy
    if ((Test-Path $shortcut) -and
        ((New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath -eq $exe)) {
        Remove-Item $shortcut
    }
    Stop-Presence
    $venv = Join-Path $repo '.venv'
    if (Test-Path $venv) { Remove-Item $venv -Recurse -Force }
    Write-Host "Removed this checkout's profile hook and autostart shortcut, and .venv; stopped running instances."
    Write-Host "Your settings in $env:APPDATA\warp_rpc were left alone."
    return
}

# 1) profile hook
if ($ProfileHook) {
    foreach ($p in $profiles) {
        New-Item -ItemType Directory -Force (Split-Path $p) | Out-Null
        if (-not (Test-Path $p)) { New-Item -ItemType File $p | Out-Null }
        if (-not (Select-String -Path $p -Pattern '# warp-discord-presence$' -Quiet)) {
            Add-Content -Path $p -Value "`r`n$hookLine" -Encoding UTF8
            Write-Host "Added hook to $p"
        }
    }
    $policy = Get-ExecutionPolicy -Scope CurrentUser
    if ($policy -in 'Undefined', 'Restricted', 'AllSigned') {
        Write-Warning "Your execution policy ($policy) may block profile scripts. Run:`n  Set-ExecutionPolicy -Scope CurrentUser RemoteSigned"
    }
}

# 2) build and autostart
if ($Autostart) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'cargo was not found. Install Rust from https://rustup.rs and open a new terminal.'
    }
    # Reuse the ID from the existing shortcut when -ClientId is left out (never printed)
    if (-not $ClientId -and (Test-Path $shortcut)) {
        $old = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).Arguments
        if ($old -match '--client-id\s+(\d+)') { $ClientId = $Matches[1] }
    }
    if ($ClientId -notmatch '^\d+$') { throw 'Pass -ClientId <your Discord Application ID> with -Autostart.' }

    Stop-Presence
    Write-Host 'Building (cargo build --release --locked) ...'
    Push-Location $repo
    try {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit code $LASTEXITCODE)." }
    } finally { Pop-Location }

    $ws  = New-Object -ComObject WScript.Shell
    $lnk = $ws.CreateShortcut($shortcut)
    $lnk.TargetPath       = $exe
    $lnk.Arguments        = "--client-id $ClientId"
    $lnk.WorkingDirectory = $repo
    $lnk.Save()
    Start-Process -FilePath $exe -ArgumentList "--client-id $ClientId" -WorkingDirectory $repo
    Write-Host "Autostart shortcut created and started. Log: $log"
}
