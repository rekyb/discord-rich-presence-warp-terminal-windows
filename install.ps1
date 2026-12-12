<#
.SYNOPSIS
  Set up Warp Discord Rich Presence on Windows.
.EXAMPLE
  .\install.ps1 -ClientId 123456789012345678 -ProfileHook -Autostart
.EXAMPLE
  .\install.ps1 -Uninstall
#>
param(
    [string]$ClientId,      # Discord Application ID (needed for -Autostart)
    [switch]$ProfileHook,   # add the status writer to your PowerShell profile
    [switch]$Autostart,     # start at login (Startup folder shortcut, no console window)
    [switch]$Uninstall      # remove the profile line and the Startup shortcut
)
$ErrorActionPreference = 'Stop'
$repo     = $PSScriptRoot
$hook     = Join-Path $repo 'shell\warp_rpc.ps1'
$hookLine = ". `"$hook`"  # warp-discord-presence"
$shortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'Warp Discord Presence.lnk'
# Both Windows PowerShell 5.1 and pwsh 7 profiles, so the hook works in whichever Warp launches
$docs     = [Environment]::GetFolderPath('MyDocuments')
$profiles = @(
    (Join-Path $docs 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1'),
    (Join-Path $docs 'PowerShell\Microsoft.PowerShell_profile.ps1')
)

if ($Uninstall) {
    foreach ($p in $profiles) {
        if (Test-Path $p) {
            $kept = Get-Content $p | Where-Object { $_ -notmatch '# warp-discord-presence$' }
            Set-Content -Path $p -Value $kept -Encoding UTF8
        }
    }
    if (Test-Path $shortcut) { Remove-Item $shortcut }
    Get-CimInstance Win32_Process -Filter "Name='pythonw.exe'" |
        Where-Object { $_.CommandLine -like '*warp_discord_presence.py*' } |
        ForEach-Object { Stop-Process -Id $_.ProcessId }
    Write-Host 'Removed profile hook and autostart shortcut.'
    return
}

# 1) venv + dependencies
$venvPy = Join-Path $repo '.venv\Scripts\python.exe'
if (-not (Test-Path $venvPy)) {
    Write-Host 'Creating .venv ...'
    if (Get-Command py -ErrorAction SilentlyContinue) { py -3 -m venv (Join-Path $repo '.venv') }
    else { python -m venv (Join-Path $repo '.venv') }
}
& $venvPy -m pip install --disable-pip-version-check -q -r (Join-Path $repo 'requirements.txt')
Write-Host 'Dependencies installed.'

# 2) profile hook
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

# 3) autostart
if ($Autostart) {
    if ($ClientId -notmatch '^\d+$') { throw 'Pass -ClientId <your Discord Application ID> with -Autostart.' }
    $pyw = Join-Path $repo '.venv\Scripts\pythonw.exe'
    $ws  = New-Object -ComObject WScript.Shell
    $lnk = $ws.CreateShortcut($shortcut)
    $lnk.TargetPath       = $pyw
    $lnk.Arguments        = "`"$(Join-Path $repo 'warp_discord_presence.py')`" --client-id $ClientId"
    $lnk.WorkingDirectory = $repo
    $lnk.Save()
    Start-Process -FilePath $pyw -ArgumentList $lnk.Arguments -WorkingDirectory $repo
    Write-Host "Autostart shortcut created and started. Log: $env:LOCALAPPDATA\warp_rpc\warp_rpc.log"
}
