<#
.SYNOPSIS
  Tests the installer's profile hook, execution policy and shortcut code (profilehook.iss, shortcut.iss) on throwaway files.
.DESCRIPTION
  Compiles test-profilehook.iss, runs it against files in a temp folder and compares the
  results byte for byte. The real PowerShell profiles and Startup shortcut are never read or written.
#>
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot

$iscc = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue; if ($cmd) { $iscc = $cmd.Source } }
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) was not found. Install it with: winget install --id JRSoftware.InnoSetup -e --silent --accept-source-agreements --accept-package-agreements' }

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

$HL = '. "c:\apps\warp discord presence\SHELL\warp_rpc.ps1"  # warp-discord-presence'   # same script, other case
$u16le = [byte[]](0xFF, 0xFE) + [Text.Encoding]::Unicode.GetBytes("x$crlf$R$crlf")
$u16be = [byte[]](0xFE, 0xFF) + [Text.Encoding]::BigEndianUnicode.GetBytes("x$crlf$H$crlf")

# name = @(input bytes or $null for a missing file, expected bytes or $null for still missing)
# Install (add-*) drops every marked line; uninstall (remove-*) drops only lines for the
# installed script (C:\Apps\Warp Discord Presence\shell\warp_rpc.ps1) and keeps the repo line $R.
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
    'add-utf16le'              = @($u16le, $u16le)
    'add-utf16be'              = @($u16be, $u16be)
    'remove-bom-crlf'          = @((Join-Bytes $bom (ConvertTo-Utf8 "a$crlf$H$crlf$R${crlf}b$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "a$crlf$R${crlf}b$crlf")))
    'remove-other-case'        = @((ConvertTo-Utf8 "a$crlf$HL$crlf"), (ConvertTo-Utf8 "a$crlf"))
    'remove-nonascii'          = @((Join-Bytes $bom (ConvertTo-Utf8 "a$crlf$HN$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "a$crlf")))
    'remove-repo-only'         = @((ConvertTo-Utf8 "a$crlf$R$crlf"), (ConvertTo-Utf8 "a$crlf$R$crlf"))
    'remove-none'              = @((ConvertTo-Utf8 "a${crlf}b"), (ConvertTo-Utf8 "a${crlf}b"))
    'remove-missing'           = @($null, $null)
    'remove-last-no-eol'       = @((ConvertTo-Utf8 "a`n$H"), (ConvertTo-Utf8 "a`n"))
    'remove-gbk'               = @((Join-Bytes (ConvertTo-Gbk "$zh$crlf") (ConvertTo-Utf8 "$H$crlf")), (ConvertTo-Gbk "$zh$crlf"))
    'remove-utf16le'           = @($u16le, $u16le)
    # A file left with only a BOM and whitespace is deleted; one with nothing to remove stays.
    'remove-only-hook'         = @((ConvertTo-Utf8 "$H$crlf"), $null)
    'remove-bom-only'          = @((Join-Bytes $bom (ConvertTo-Utf8 "$H$crlf")), $null)
    'remove-bom-blank'         = @((Join-Bytes $bom (ConvertTo-Utf8 "$crlf$H$crlf  `t$crlf")), $null)
    'remove-empty-nothing'     = @((ConvertTo-Utf8 ''), (ConvertTo-Utf8 ''))
    'remove-first-line-bom'    = @((Join-Bytes $bom (ConvertTo-Utf8 "$H$crlf$R$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "$R$crlf")))
    'add-first-line-bom'       = @((Join-Bytes $bom (ConvertTo-Utf8 "$R$crlf$zh$crlf")), (Join-Bytes $bom (ConvertTo-Utf8 "$zh$crlf$H$crlf")))
}
# Files that must keep their modification time, and cases that must report "skipped (UTF-16)"
$untouched = 'add-utf16le', 'add-utf16be', 'remove-repo-only', 'remove-none', 'remove-utf16le', 'remove-empty-nothing'
$wantSkipped = 'add-utf16le', 'add-utf16be', 'remove-utf16le'

# Shortcut cases. lnkdel-*: deleted only when the target is $work\OWN.exe (any case).
# lnkid-*: the --client-id parsed from the shortcut's arguments (dummy IDs).
$lnkDel = [ordered]@{ 'lnkdel-own' = @('own.exe', $true); 'lnkdel-other' = @('other.exe', $false) }

# Execution policy cases: registry values in EffectivePsPolicy's order ('' = absent):
# machine GPO EnableScripts, machine GPO policy, user GPO EnableScripts, user GPO policy,
# CurrentUser policy, LocalMachine policy. Expected: "<effective policy>|run" or "|skip".
$policy = [ordered]@{
    'policy-none'              = @(@('', '', '', '', '', ''), 'Restricted|skip')
    'policy-user-remotesigned' = @(@('', '', '', '', 'RemoteSigned', ''), 'RemoteSigned|run')
    'policy-machine-only'      = @(@('', '', '', '', '', 'RemoteSigned'), 'RemoteSigned|run')
    'policy-user-undefined'    = @(@('', '', '', '', 'Undefined', 'Unrestricted'), 'Unrestricted|run')
    'policy-user-beats-machine' = @(@('', '', '', '', 'AllSigned', 'RemoteSigned'), 'AllSigned|skip')
    'policy-bypass'            = @(@('', '', '', '', 'Bypass', ''), 'Bypass|run')
    'policy-default'           = @(@('', '', '', '', 'Default', ''), 'Restricted|skip')
    'policy-restricted'        = @(@('', '', '', '', 'Restricted', 'RemoteSigned'), 'Restricted|skip')
    'policy-lowercase'         = @(@('', '', '', '', 'remotesigned', ''), 'remotesigned|run')
    'policy-unknown'           = @(@('', '', '', '', 'Foo', ''), 'Foo|skip')
    'policy-gpo-off'           = @(@('0', '', '', '', 'RemoteSigned', ''), 'Restricted|skip')
    'policy-usergpo-allsigned' = @(@('', '', '1', 'AllSigned', 'RemoteSigned', ''), 'AllSigned|skip')
    'policy-machinegpo-first'  = @(@('1', 'RemoteSigned', '1', 'Restricted', '', ''), 'RemoteSigned|run')
    'policy-gpo-no-value'      = @(@('1', '', '', '', 'RemoteSigned', ''), 'RemoteSigned|run')
    'policy-gpo-not-enabled'   = @(@('', 'Unrestricted', '', '', '', ''), 'Restricted|skip')
}
$lnkId = [ordered]@{
    'lnkid-plain'  = @('--client-id 111222333', '111222333')
    'lnkid-middle' = @('--foo --client-id   444555 --bar', '444555')
    'lnkid-glued'  = @('--client-idx 5', '')
    'lnkid-none'   = @('', '')
}

function CasePath($name) {
    if ($name -like '*newdir*') { Join-Path $work "newdir\$name" } else { Join-Path $work $name }
}
foreach ($name in $table.Keys) {
    [IO.File]::WriteAllBytes((Join-Path $cases $name), [byte[]]@())
    $in = $table[$name][0]
    if ($null -ne $in) { [IO.File]::WriteAllBytes((CasePath $name), [byte[]]$in) }
}
$stamps = @{}
foreach ($name in $untouched) { $stamps[$name] = (Get-Item (CasePath $name)).LastWriteTimeUtc }

$ws = New-Object -ComObject WScript.Shell
foreach ($t in 'own.exe', 'other.exe') { [IO.File]::WriteAllBytes((Join-Path $work $t), [byte[]]@()) }
foreach ($name in $lnkDel.Keys) {
    [IO.File]::WriteAllBytes((Join-Path $cases $name), [byte[]]@())
    $l = $ws.CreateShortcut((Join-Path $work "$name.lnk")); $l.TargetPath = Join-Path $work $lnkDel[$name][0]; $l.Save()
}
foreach ($name in $lnkId.Keys) {
    [IO.File]::WriteAllBytes((Join-Path $cases $name), [byte[]]@())
    $l = $ws.CreateShortcut((Join-Path $work "$name.lnk")); $l.TargetPath = Join-Path $work 'own.exe'; $l.Arguments = $lnkId[$name][0]; $l.Save()
}
foreach ($name in $policy.Keys) {
    [IO.File]::WriteAllBytes((Join-Path $cases $name), [byte[]]@())
    [IO.File]::WriteAllText((Join-Path $work "$name.in"), ($policy[$name][0] -join '|'), $utf8)
}
Start-Sleep -Milliseconds 50

function Write-Result([bool]$ok, [string]$name) {
    Write-Host ("{0}  {1}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name)
    if (-not $ok) { $script:failures++ }
}

try {
    & $iscc /Q "/O$work" (Join-Path $here 'test-profilehook.iss')
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed (exit code $LASTEXITCODE)." }
    $p = Start-Process -FilePath (Join-Path $work 'test-profilehook.exe') -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES `"/CASES=$work`"" -Wait -PassThru
    if (-not (Test-Path (Join-Path $work 'done.txt'))) { throw "The test setup did not run (exit code $($p.ExitCode))." }
    if (Test-Path (Join-Path $work 'failed.txt')) { throw "Calls failed: $(Get-Content (Join-Path $work 'failed.txt'))" }
    $skipped = @(if (Test-Path (Join-Path $work 'skipped.txt')) { Get-Content (Join-Path $work 'skipped.txt') })
    $deleted = @(if (Test-Path (Join-Path $work 'deleted.txt')) { Get-Content (Join-Path $work 'deleted.txt') })

    $failures = 0
    foreach ($name in $table.Keys) {
        $want = $table[$name][1]
        $path = CasePath $name
        # The comma keeps an empty file's empty array from unrolling to $null
        $got = if (Test-Path $path) { , [IO.File]::ReadAllBytes($path) } else { $null }
        $ok = if ($null -eq $want) { $null -eq $got } else { ($null -ne $got) -and ([Convert]::ToBase64String($got) -eq [Convert]::ToBase64String([byte[]]$want)) }
        if ($stamps.ContainsKey($name) -and (Get-Item $path).LastWriteTimeUtc -ne $stamps[$name]) { $ok = $false }
        if (($wantSkipped -contains $name) -ne ($skipped -contains $name)) { $ok = $false }
        Write-Result $ok $name
        if (-not $ok) {
            if ($null -ne $got) { Write-Host ('      got:  ' + [BitConverter]::ToString($got)) }
            if ($null -ne $want) { Write-Host ('      want: ' + [BitConverter]::ToString([byte[]]$want)) }
        }
    }
    foreach ($name in $lnkDel.Keys) {
        $shouldDelete = $lnkDel[$name][1]
        $exists = Test-Path (Join-Path $work "$name.lnk")
        Write-Result (($exists -ne $shouldDelete) -and (($deleted -contains $name) -eq $shouldDelete)) $name
    }
    foreach ($name in $lnkId.Keys) {
        $got = [IO.File]::ReadAllText((Join-Path $work "$name.out"))
        Write-Result ($got -eq $lnkId[$name][1]) $name
    }
    foreach ($name in $policy.Keys) {
        $out = Join-Path $work "$name.out"
        $got = if (Test-Path $out) { [IO.File]::ReadAllText($out) } else { '(no output)' }
        $ok = $got -ceq $policy[$name][1]
        Write-Result $ok $name
        if (-not $ok) { Write-Host "      got: $got  want: $($policy[$name][1])" }
    }
    $total = $table.Count + $lnkDel.Count + $lnkId.Count + $policy.Count
    if ($failures) { throw "$failures of $total installer code case(s) failed." }
    Write-Host "All $total installer code cases passed."
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
