# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding(DefaultParameterSetName = 'Archive')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Archive')][string]$Directory,
    [Parameter(ParameterSetName = 'Archive')][string]$Revision = 'HEAD',
    [Parameter(ParameterSetName = 'Archive')][string]$IdentityExecutable,
    [Parameter(Mandatory, ParameterSetName = 'Executable')][string]$ExecutablePath,
    [Parameter(Mandatory, ParameterSetName = 'Executable')][string]$Version,
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string]$SigningThumbprint
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

function Test-StudioExecutable {
    param([string]$Path, [string]$ExpectedVersion, [string]$CopyrightLine)
    $item = Get-Item -LiteralPath $Path
    $info = $item.VersionInfo
    if ($info.ProductName -ne 'HREN Studio' -or $info.FileDescription -ne 'HREN Studio' -or
        $info.InternalName -ne 'hren-studio' -or $info.OriginalFilename -ne 'HREN-Studio.exe' -or
        $info.FileVersion -ne $ExpectedVersion -or $info.ProductVersion -ne $ExpectedVersion -or
        $info.LegalCopyright -cne $CopyrightLine -or $info.Comments -notlike '*GPLv3 + Commercial License*') {
        throw 'Release resource metadata mismatch.'
    }
    $bytes = [IO.File]::ReadAllBytes($item.FullName)
    if ($bytes.Length -lt 64 -or [BitConverter]::ToUInt16($bytes, 0) -ne 0x5a4d) { throw 'Invalid PE image.' }
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 26) -or
        [BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($bytes, $pe + 24) -ne 0x20b) {
        throw 'Release executable must be a Windows x64 PE image.'
    }
    # Require a path-like string, rather than a chance three-byte match in machine code.
    $segment = '[\p{L}\p{N}_.()@+~ -]'
    $pathPattern = "(?i)(?<![\p{L}\p{N}_])(?:[a-z]:[\\/](?:$segment{1,100}[\\/])+$segment{1,100}|[a-z]:[\\/]$segment{1,100}\.[a-z0-9]{1,10}|\\\\$segment{2,100}\\$segment{2,100}\\$segment{1,100}|/(?:Users|home|var/tmp|tmp|root)/$segment{2,100})"
    $texts = @([Text.Encoding]::UTF8.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes),
        [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1))
    foreach ($text in $texts) {
        if ([regex]::IsMatch($text, $pathPattern)) { throw 'Release executable contains an absolute path.' }
        foreach ($privatePath in @($root, $env:USERPROFILE, $env:CARGO_HOME, $env:RUSTUP_HOME,
                $env:CARGO_TARGET_DIR, $env:TEMP, $env:TMP)) {
            if ($privatePath -and [IO.Path]::IsPathFullyQualified($privatePath)) {
                foreach ($variant in @($privatePath.Replace('\','/'), $privatePath.Replace('/','\'))) {
                    if ($text.IndexOf($variant.TrimEnd('/','\'), [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                        throw 'Release executable contains a local build path.'
                    }
                }
            }
        }
    }
    if ($SigningThumbprint) {
        $signature = Get-AuthenticodeSignature -LiteralPath $item.FullName
        if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate -or
            $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint) {
            throw 'The requested Authenticode signature is absent or invalid.'
        }
    }
}

if ($PSCmdlet.ParameterSetName -eq 'Executable') {
    Test-StudioExecutable -Path $ExecutablePath -ExpectedVersion $Version -CopyrightLine (Get-Content -LiteralPath "$root/COPYRIGHT" -First 1)
    Write-Output 'Verified release executable metadata and path scan.'
    return
}

function Get-GitText {
    param([string[]]$Arguments)
    $start = [Diagnostics.ProcessStartInfo]::new('git')
    $start.UseShellExecute = $false
    $start.WorkingDirectory = $root
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $errorRead = $process.StandardError.ReadToEndAsync()
        $output = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        $null = $errorRead.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw 'Could not read the expected Git revision.' }
        return $output
    } finally { $process.Dispose() }
}

function Get-ZipFiles {
    param($Archive, [string]$Prefix, $ExpectedFiles)
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $files = [Collections.Generic.Dictionary[string, object]]::new([StringComparer]::Ordinal)
    foreach ($entry in $Archive.Entries) {
        $name = $entry.FullName
        if (!$name.StartsWith($Prefix, [StringComparison]::Ordinal) -or !$seen.Add($name) -or
            $name.Contains('\') -or $name -match '[\x00-\x1f<>:"|?*]' -or
            (($entry.ExternalAttributes -shr 16) -band 0xf000) -eq 0xa000 -or
            ($entry.ExternalAttributes -band 0x400)) { throw 'Unsafe or duplicated ZIP entry.' }
        $relative = $name.Substring($Prefix.Length)
        $isDirectory = $name.EndsWith('/')
        $parts = $relative.TrimEnd('/').Split('/')
        if ($relative -and ($parts | Where-Object { !$_.Length -or $_ -eq '.' -or $_ -eq '..' -or
                $_ -match '[. ]$|^(?i:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)' })) {
            throw 'Invalid ZIP entry path.'
        }
        if ($isDirectory) {
            if ($entry.Length -ne 0 -or ($relative -and !($ExpectedFiles | Where-Object {
                    $_.StartsWith($relative, [StringComparison]::Ordinal) }))) { throw 'Unexpected ZIP directory.' }
        } elseif ($relative -cin $ExpectedFiles) {
            $files.Add($relative, $entry)
        } else { throw 'Unexpected ZIP file.' }
    }
    if ($files.Count -ne $ExpectedFiles.Count) { throw 'ZIP is missing expected files.' }
    return ,$files
}

function Get-BlobHash {
    param($Entry, [string]$Expected)
    $algorithm = if ($Expected.Length -eq 40) { [Security.Cryptography.HashAlgorithmName]::SHA1 } else { [Security.Cryptography.HashAlgorithmName]::SHA256 }
    $hash = [Security.Cryptography.IncrementalHash]::CreateHash($algorithm)
    $stream = $Entry.Open()
    try {
        $hash.AppendData([Text.Encoding]::ASCII.GetBytes("blob $($Entry.Length)`0"))
        $buffer = [byte[]]::new(65536)
        $total = 0L
        while (($count = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $hash.AppendData($buffer, 0, $count)
            $total += $count
        }
        if ($total -ne $Entry.Length) { throw 'Incomplete ZIP entry.' }
        return [Convert]::ToHexString($hash.GetHashAndReset()).ToLowerInvariant()
    } finally { $stream.Dispose(); $hash.Dispose() }
}

$Directory = (Resolve-Path -LiteralPath $Directory).Path
$head = (Get-GitText @('rev-parse','--verify',"$Revision^{commit}")).Trim()
if ($head -notmatch '^[0-9a-f]{40,64}$') { throw 'Invalid revision.' }
$manifest = Get-GitText @('show', "${head}:Cargo.toml")
if ($manifest -notmatch '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$') { throw 'Cannot determine the release version.' }
$version = $Matches[1]
$copyright = (Get-GitText @('show', "${head}:COPYRIGHT")).Split("`n")[0].TrimEnd("`r")
$base = "HREN-Studio-$version-win64"
$sourceZip = "hren-studio-$version-source.zip"
$windowsZip = "$base.zip"
$installer = "$base.msi"
$expectedOutput = @($sourceZip, $windowsZip, $installer, 'SHA256SUMS.txt')
$actual = @(Get-ChildItem -LiteralPath $Directory -Force)
if ($actual.Count -ne 4 -or ($actual | Where-Object { $_.PSIsContainer -or $_.Name -cnotin $expectedOutput -or $_.LinkType })) {
    throw 'Release directory must contain exactly the source and portable archives, installer and checksum file.'
}
$lines = @(Get-Content -LiteralPath "$Directory/SHA256SUMS.txt")
if ($lines.Count -ne 3) { throw 'Unexpected checksum manifest.' }
$seenSums = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
foreach ($line in $lines) {
    if ($line -notmatch '^([a-fA-F0-9]{64})  ([a-zA-Z0-9.-]+\.(?:zip|msi))$') { throw 'Invalid checksum line.' }
    $digest, $name = $Matches[1], $Matches[2]
    if ($name -cnotin @($sourceZip,$windowsZip,$installer) -or !$seenSums.Add($name) -or
        (Get-FileHash -LiteralPath "$Directory/$name" -Algorithm SHA256).Hash -ne $digest) { throw 'Release checksum mismatch.' }
}

$tree = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
foreach ($line in (Get-GitText @('ls-tree','-r','-z','--full-tree',$head)).Split("`0", [StringSplitOptions]::RemoveEmptyEntries)) {
    if ($line -notmatch '^100(?:644|755) blob ([a-f0-9]{40,64})\t([^\r\n]+)$') { throw 'Unsupported source tree entry.' }
    $tree.Add($Matches[2], $Matches[1])
}
$licenseFiles = @('AUTHORS.md','COMMERCIAL.md','COPYRIGHT','LICENSE','SOURCE.txt',
    'LICENSES/LicenseRef-HREN-Commercial.txt','THIRD-PARTY-NOTICES.txt')
foreach ($file in $licenseFiles) { if (!$tree.ContainsKey($file)) { throw 'Expected license or source information missing from Git.' } }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead("$Directory/$sourceZip")
try {
    $files = Get-ZipFiles $archive 'hren-studio/' @($tree.Keys)
    foreach ($key in $tree.Keys) {
        if ((Get-BlobHash $files[$key] $tree[$key]) -cne $tree[$key]) { throw "Source archive differs from the expected Git revision: $key" }
    }
} finally { $archive.Dispose() }

$archive = [IO.Compression.ZipFile]::OpenRead("$Directory/$windowsZip")
$tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('/','\')
$temporary = Join-Path $tempRoot ('hren-verify-' + [guid]::NewGuid().ToString('N'))
try {
    $files = Get-ZipFiles $archive "$base/" ($licenseFiles + @('HREN-Studio.exe','WebView2Loader.dll'))
    foreach ($file in $licenseFiles) {
        if ((Get-BlobHash $files[$file] $tree[$file]) -cne $tree[$file]) { throw "Release notice differs from source: $file" }
    }
    $loader = $files['WebView2Loader.dll'].Open()
    try { $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($loader)) }
    finally { $loader.Dispose() }
    if ($digest -ne '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5') { throw 'Unexpected WebView2 loader.' }
    # Extract only the explicit file list, never a path supplied by the ZIP.
    New-Item -ItemType Directory -Path $temporary | Out-Null
    New-Item -ItemType Directory -Path "$temporary/LICENSES" | Out-Null
    foreach ($file in ($licenseFiles + @('HREN-Studio.exe','WebView2Loader.dll'))) {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($files[$file], "$temporary/$file")
    }
    Test-StudioExecutable -Path "$temporary/HREN-Studio.exe" -ExpectedVersion $version -CopyrightLine $copyright
    $msiArgs = @{ Path = "$Directory/$installer"; ApplicationDirectory = $temporary; Version = $version }
    if ($IdentityExecutable) { $msiArgs.IdentityExecutable = $IdentityExecutable }
    if ($SigningThumbprint) {
        $signature = Get-AuthenticodeSignature -LiteralPath "$Directory/$installer"
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint) {
            throw 'The requested installer signature is absent or invalid.'
        }
        $msiArgs.SigningThumbprint = $SigningThumbprint
    }
    & "$PSScriptRoot/verify-msi.ps1" @msiArgs
} finally {
    $archive.Dispose()
    if ((Test-Path -LiteralPath $temporary) -and
        (Split-Path -Parent ([IO.Path]::GetFullPath($temporary))) -eq $tempRoot -and
        (Split-Path -Leaf $temporary) -match '^hren-verify-[0-9a-f]{32}$') {
        Remove-Item -LiteralPath $temporary -Recurse -Force
    }
}
Write-Output "Verified both release archives and the installer for revision $head."
