<#
.SYNOPSIS
  Tests the installer's profile hook code (profilehook.iss) on throwaway files.
.DESCRIPTION
  Compiles test-profilehook.iss, runs it against files in a temp folder and compares the
  results byte for byte. The real PowerShell profiles are never read or written.
#>
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot

$iscc = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue; if ($cmd) { $iscc = $cmd.Source } }
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) was not found. Install it with: winget install --id JRSoftware.InnoSetup -e' }

$work = Join-Path ([IO.Path]::GetTempPath()) ("wdp-hooktest-" + [guid]::NewGuid().ToString('N'))
$cases = Join-Path $work 'cases'
New-Item -ItemType Directory -Force $cases | Out-Null

$utf8 = New-Object Text.UTF8Encoding($false)
$gbk = [Text.Encoding]::GetEncoding(936)
function ConvertTo-Utf8([string]$s) { , $utf8.GetBytes($s) }          # UTF-8 bytes, no BOM
function ConvertTo-Gbk([string]$s) { , $gbk.GetBytes($s) }           # GBK bytes
function Join-Bytes { $out = New-Object Collections.Generic.List[byte]; foreach ($a in $args) { $out.AddRange([byte[]]$a) }; , $out.ToArray() }
$bom = [byte[]](0xEF, 0xBB, 0xBF)
$crlf = "`r`n"
$H  = '. "C:\Apps\Warp Discord Presence\shell\warp_rpc.ps1"  # warp-discord-presence'
$HN = ". `"C:\Users\J$([char]0xFC)rgen\$([char]0x5DE5)$([char]0x5177)\shell\warp_rpc.ps1`"  # warp-discord-presence"
$R  = '. "C:\Projects\repo\shell\warp_rpc.ps1"  # warp-discord-presence'
$zh = "# $([char]0x4E2D)$([char]0x6587)"

# name = @(input bytes or $null for a missing file, expected bytes or $null for still missing)
$table = [ordered]@{
    'add-missing'              = @($null, (Join-Bytes $bom (ConvertTo-Utf8 "$H$crlf")))
    'add-newdir-missing'       = @($null, (Join-Bytes $bom (ConvertTo-Utf8 "$H$crlf")))
    'add-empty'                = @((ConvertTo-Utf8 ''), (Join-Bytes $bom (ConvertTo-Utf8 "$H$crlf")))
    'add-bom-crlf-repo'        = @((Join-Bytes $bom (ConvertTo-Utf8 "Import-Module x$crlf$crlf$R${crlf}Set-Alias a b$crlf")),
                                   (Join-Bytes $bom (ConvertTo-Utf8 "Import-Module x$crlf${crlf}Set-Alias a b$crlf$H$crlf")))
    'add-lf-noeol'             = @((ConvertTo-Utf8 "a`nb"), (ConvertTo-Utf8 "a`nb`n$H`n"))
    'add-gbk'                  = @((Join-Bytes (ConvertTo-Gbk "$zh$crlf") (ConvertTo-Utf8 "$R$crlf")), (Join-Bytes (ConvertTo-Gbk "$zh$crlf") (ConvertTo-Utf8 "$H$crlf")))
    'add-idempotent'           = @((Join-Bytes $bom (ConvertTo-Utf8 "x$crlf$H$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "x$crlf$H$crlf")))
    'add-nonascii-ascii-nobom' = @((ConvertTo-Utf8 "x$crlf"), (Join-Bytes $bom (ConvertTo-Utf8 "x$crlf$HN$crlf")))
    'add-utf8-nobom'           = @((ConvertTo-Utf8 "# $([char]0xFC)$crlf"), (ConvertTo-Utf8 "# $([char]0xFC)$crlf$H$crlf"))
    'add-trailing-space'       = @((ConvertTo-Utf8 "x$crlf$R   $crlf"), (ConvertTo-Utf8 "x$crlf$H$crlf"))
    'add-marker-midline'       = @((ConvertTo-Utf8 "# warp-discord-presence is cool$crlf"), (ConvertTo-Utf8 "# warp-discord-presence is cool$crlf$H$crlf"))
    'remove-bom-crlf'          = @((Join-Bytes $bom (ConvertTo-Utf8 "a$crlf$R${crlf}b$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "a${crlf}b$crlf")))
    'remove-none'              = @((ConvertTo-Utf8 "a${crlf}b"), (ConvertTo-Utf8 "a${crlf}b"))
    'remove-missing'           = @($null, $null)
    'remove-last-no-eol'       = @((ConvertTo-Utf8 "a`n$R"), (ConvertTo-Utf8 "a`n"))
    'remove-gbk'               = @((Join-Bytes (ConvertTo-Gbk "$zh$crlf") (ConvertTo-Utf8 "$R$crlf")), (ConvertTo-Gbk "$zh$crlf"))
}

function CasePath($name) {
    if ($name -like '*newdir*') { Join-Path $work "newdir\$name" } else { Join-Path $work $name }
}
foreach ($name in $table.Keys) {
    [IO.File]::WriteAllBytes((Join-Path $cases $name), [byte[]]@())
    $in = $table[$name][0]
    if ($null -ne $in) { [IO.File]::WriteAllBytes((CasePath $name), [byte[]]$in) }
}
$noneStamp = (Get-Item (CasePath 'remove-none')).LastWriteTimeUtc
Start-Sleep -Milliseconds 50

try {
    & $iscc /Q "/O$work" (Join-Path $here 'test-profilehook.iss')
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed (exit code $LASTEXITCODE)." }
    $p = Start-Process -FilePath (Join-Path $work 'test-profilehook.exe') -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES `"/CASES=$work`"" -Wait -PassThru
    if (-not (Test-Path (Join-Path $work 'done.txt'))) { throw "The test setup did not run (exit code $($p.ExitCode))." }
    if (Test-Path (Join-Path $work 'failed.txt')) { throw "Calls failed: $(Get-Content (Join-Path $work 'failed.txt'))" }

    $failures = 0
    foreach ($name in $table.Keys) {
        $want = $table[$name][1]
        $path = CasePath $name
        $got = if (Test-Path $path) { [IO.File]::ReadAllBytes($path) } else { $null }
        $ok = if ($null -eq $want) { $null -eq $got } else { ($null -ne $got) -and ([Convert]::ToBase64String($got) -eq [Convert]::ToBase64String([byte[]]$want)) }
        if ($name -eq 'remove-none' -and (Get-Item $path).LastWriteTimeUtc -ne $noneStamp) { $ok = $false }
        Write-Host ("{0}  {1}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name)
        if (-not $ok) {
            $failures++
            if ($null -ne $got) { Write-Host ('      got:  ' + [BitConverter]::ToString($got)) }
            if ($null -ne $want) { Write-Host ('      want: ' + [BitConverter]::ToString([byte[]]$want)) }
        }
    }
    if ($failures) { throw "$failures profile hook case(s) failed." }
    Write-Host "All $($table.Count) profile hook cases passed."
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
