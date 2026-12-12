# Warp Discord Rich Presence: status writer for PowerShell (Windows PowerShell 5.1 and pwsh 7).
# Dot-source this from your $PROFILE:   . "C:\path\to\repo\shell\warp_rpc.ps1"
# It wraps your existing prompt (works with Warp, oh-my-posh, starship) and writes
# %LOCALAPPDATA%\warp_rpc\status.json only when the folder changes. The Python script
# reads the git branch itself, so no git.exe call happens on each prompt.

if (-not $env:RPC_STATUS_FILE) {
    $env:RPC_STATUS_FILE = Join-Path $env:LOCALAPPDATA 'warp_rpc\status.json'
}
$global:__WarpRpcShell = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh' } else { 'powershell' }
$global:__WarpRpcLastCwd = $null

function global:Update-WarpRpcStatus {
    try {
        $loc = $ExecutionContext.SessionState.Path.CurrentLocation
        if ($loc.Provider.Name -ne 'FileSystem') { return }  # skip HKLM:, Env:, etc.
        $cwd = $loc.ProviderPath
        if ($cwd -eq $global:__WarpRpcLastCwd) { return }
        $global:__WarpRpcLastCwd = $cwd
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($env:RPC_STATUS_FILE)) | Out-Null
        $json = @{ cwd = $cwd; shell = $global:__WarpRpcShell; ts = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() } |
            ConvertTo-Json -Compress
        [IO.File]::WriteAllText($env:RPC_STATUS_FILE, $json)  # UTF-8, no BOM
    } catch { }
}

# Wrap whatever prompt is defined so far. Guard against double-wrapping if the profile is re-sourced.
if (-not $global:__WarpRpcOrigPrompt) {
    $global:__WarpRpcOrigPrompt = $function:prompt
    function global:prompt {
        Update-WarpRpcStatus
        & $global:__WarpRpcOrigPrompt
    }
}
