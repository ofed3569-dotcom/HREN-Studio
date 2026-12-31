# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputFile,
    [Parameter(Mandatory)][ValidatePattern('^\d{1,5}\.\d{1,5}\.\d{1,5}(?:\.\d{1,5})?$')]
    [string]$Version
)

$ErrorActionPreference = 'Stop'
if (-not [IO.Path]::IsPathRooted($OutputFile)) {
    throw 'OutputFile must be an absolute path.'
}
$resolvedOutput = [IO.Path]::GetFullPath($OutputFile)
if ([IO.Path]::GetFileName($resolvedOutput) -ne 'HREN-Identity.exe') {
    throw 'OutputFile must name HREN-Identity.exe.'
}
$parsedVersion = [version]$Version
if ($parsedVersion.Major -gt 65534 -or $parsedVersion.Minor -gt 65534 -or
    $parsedVersion.Build -gt 65534 -or $parsedVersion.Revision -gt 65534) {
    throw 'Version components must be in the range 0–65534.'
}
$assemblyVersion = if ($parsedVersion.Revision -lt 0) { "$Version.0" } else { $Version }
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
$source = Join-Path $PSScriptRoot '..\installer\Identity.cs'
if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
    throw '.NET Framework 4.8 64-bit C# compiler is unavailable.'
}

$tempDirectory = Join-Path ([IO.Path]::GetTempPath()) ('hren-identity-' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($tempDirectory) | Out-Null
$assemblyInfo = Join-Path $tempDirectory 'AssemblyInfo.cs'
$temporaryExe = Join-Path $tempDirectory 'HREN-Identity.exe'
try {
    $metadata = @"
using System.Reflection;
using System.Runtime.Versioning;
[assembly: AssemblyTitle("HREN Identity")]
[assembly: AssemblyProduct("HREN Studio")]
[assembly: AssemblyDescription("Local account installation identity | GPLv3 + Commercial License")]
[assembly: AssemblyCopyright("Copyright (c) 2026 me@olegfed.ru")]
[assembly: AssemblyVersion("$assemblyVersion")]
[assembly: AssemblyFileVersion("$assemblyVersion")]
[assembly: AssemblyInformationalVersion("$Version")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]
"@
    [IO.File]::WriteAllText($assemblyInfo, $metadata, [Text.UTF8Encoding]::new($false))
    $compilerArgs = @(
        '/nologo', '/noconfig', '/nostdlib+', '/target:exe', '/platform:x64',
        '/optimize+', '/debug-', '/checked+', '/warn:4', '/warnaserror+',
        "/reference:$(Join-Path $framework 'mscorlib.dll')",
        "/reference:$(Join-Path $framework 'System.dll')",
        "/reference:$(Join-Path $framework 'System.Core.dll')",
        "/reference:$(Join-Path $framework 'System.Security.dll')",
        "/out:$temporaryExe", $source, $assemblyInfo
    )
    & $compiler @compilerArgs
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $temporaryExe -PathType Leaf)) {
        throw 'Identity helper compilation failed.'
    }
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($resolvedOutput)) | Out-Null
    [IO.File]::Copy($temporaryExe, $resolvedOutput, $true)
    Write-Output $resolvedOutput
}
finally {
    if (Test-Path -LiteralPath $assemblyInfo) { Remove-Item -LiteralPath $assemblyInfo -Force }
    if (Test-Path -LiteralPath $temporaryExe) { Remove-Item -LiteralPath $temporaryExe -Force }
    if (Test-Path -LiteralPath $tempDirectory) { Remove-Item -LiteralPath $tempDirectory -Force }
}
