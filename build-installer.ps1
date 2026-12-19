<#
.SYNOPSIS
  Build warp-rpc.exe and the Inno Setup installer into dist\.
.DESCRIPTION
  The built-in Discord Application ID comes from -ClientId or the WARP_RPC_CLIENT_ID environment
  variable. Both are optional; without one the exe has no built-in ID and users must enter theirs.
  The ID is set for this process only and is never printed.
.EXAMPLE
  .\build-installer.ps1
.EXAMPLE
  .\build-installer.ps1 -ClientId 123456789012345678
#>
param(
    [string]$ClientId   # Discord Application ID to build in (optional)
)
$ErrorActionPreference = 'Stop'
$repo = $PSScriptRoot
$dist = Join-Path $repo 'dist'

# Restored at the end, so the ID doesn't linger in the calling shell
$savedId = $env:WARP_RPC_CLIENT_ID
if ($ClientId -and $ClientId.Trim()) { $env:WARP_RPC_CLIENT_ID = $ClientId.Trim() }   # whitespace-only counts as not given
if ($env:WARP_RPC_CLIENT_ID -and $env:WARP_RPC_CLIENT_ID -notmatch '^\d+$') {
    $env:WARP_RPC_CLIENT_ID = $savedId
    throw 'The Application ID must be digits only.'
}
Write-Host "built-in Application ID: $(if ($env:WARP_RPC_CLIENT_ID) { 'yes' } else { 'no' })"

# Version from the [package] section of Cargo.toml
$cargoToml = [IO.File]::ReadAllLines((Join-Path $repo 'Cargo.toml'), [Text.Encoding]::UTF8)
$version = $null
$inPackage = $false
foreach ($line in $cargoToml) {
    if ($line -match '^\s*\[(.+)\]\s*$') { $inPackage = ($Matches[1] -eq 'package'); continue }
    if ($inPackage -and $line -match '^\s*version\s*=\s*"([^"]+)"') { $version = $Matches[1]; break }
}
if (-not $version) { throw 'Could not read the version from Cargo.toml.' }

# Find the Inno Setup compiler
$iscc = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source }
}
if (-not $iscc) {
    throw 'Inno Setup 6 (ISCC.exe) was not found. Install it with: winget install --id JRSoftware.InnoSetup -e --silent --accept-source-agreements --accept-package-agreements'
}

Write-Host "Building warp-rpc $version (cargo build --release --locked) ..."
Push-Location $repo
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit code $LASTEXITCODE)." }

    New-Item -ItemType Directory -Force $dist | Out-Null
    Write-Host "Compiling the installer with $iscc ..."
    # Without a built-in ID the wizard asks for one and won't go on without it
    $isccArgs = @("/DAppVersion=$version", "/O$dist")
    if ($env:WARP_RPC_CLIENT_ID) { $isccArgs += '/DHasBuiltinId=1' }
    & $iscc @isccArgs (Join-Path $repo 'installer\warp-rpc.iss')
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed (exit code $LASTEXITCODE)." }
} finally {
    Pop-Location
    $env:WARP_RPC_CLIENT_ID = $savedId
}

$setupName = "WarpDiscordPresence-Setup-$version.exe"
$setup = Join-Path $dist $setupName
if (-not (Test-Path $setup)) { throw "Expected $setup, but it was not created." }
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$setup.sha256", "$hash  $setupName`n", (New-Object Text.UTF8Encoding($false)))

Write-Host ''
Write-Host "Installer: $setup"
Write-Host "SHA-256:   $hash"
