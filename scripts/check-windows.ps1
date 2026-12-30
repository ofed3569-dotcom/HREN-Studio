# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [ValidateSet('gnu','msvc')][string]$ExpectedAbi,
    [switch]$Smoke
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

function Invoke-StudioCargo {
    param([string[]]$Arguments)
    & cargo @Arguments
    if ($LASTEXITCODE) { throw "Cargo failed ($LASTEXITCODE) for $Arguments" }
}

$previousPath = $env:PATH
$previousLinker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
Push-Location -LiteralPath $root
try {
    $hostLine = rustc -vV | Where-Object { $_ -match '^host: ' }
    if ($hostLine -notmatch '^host: x86_64-pc-windows-(gnu|msvc)$') {
        throw 'Use an x64 Windows host toolchain.'
    }
    $abi = $Matches[1]
    if ($ExpectedAbi -and $abi -ne $ExpectedAbi) { throw "Unexpected host ABI $abi" }
    if ($abi -eq 'gnu') {
        $sysroot = rustc --print sysroot
        $tools = Join-Path $sysroot 'lib/rustlib/x86_64-pc-windows-gnu/bin'
        $env:PATH = "$tools;$tools/self-contained;$env:PATH"
        # The Rust-supplied dlltool launches an external assembler.
        $assembler = Get-Command as.exe -CommandType Application -ErrorAction SilentlyContinue
        if (!$assembler -and (Get-Command gcc.exe -CommandType Application -ErrorAction SilentlyContinue)) {
            $candidate = gcc.exe -print-prog-name=as
            if (!$LASTEXITCODE -and $candidate -and [IO.Path]::IsPathFullyQualified($candidate)) {
                $env:PATH = "$(Split-Path -Parent $candidate);$env:PATH"
                $assembler = Get-Command as.exe -CommandType Application -ErrorAction SilentlyContinue
            }
        }
        if (!$assembler) {
            throw 'Windows GNU needs as.exe. Add the x64 MinGW-w64 binutils bin directory to PATH.'
        }
        $info = & $assembler.Source --version
        if ($LASTEXITCODE -or ($info -join ' ') -notmatch 'x86_64[-a-z0-9]*-mingw') {
            throw 'Use the MinGW-w64 x64 assembler. Check as.exe --version and PATH order.'
        }
        Write-Output $info[0]
        if (-not $previousLinker) { $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'rust-lld' }
    }

    Invoke-StudioCargo -Arguments @('fmt','--all','--check')
    $metadata = cargo metadata --format-version 1 --locked --filter-platform "x86_64-pc-windows-$abi" | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Locked metadata failed' }
    $out = Join-Path $metadata.target_directory 'release'
    if ($abi -eq 'gnu') {
        $binding = $metadata.packages | Where-Object name -eq 'webview2-com-sys'
        $dll = Join-Path (Split-Path $binding.manifest_path) 'x64/WebView2Loader.dll'
        $expected = '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5'
        if ((Get-FileHash -LiteralPath $dll).Hash -ne $expected) {
            throw 'Unexpected WebView2 loader. Check its SDK version, digest and notices.'
        }
        $env:PATH = "$(Split-Path $dll);$env:PATH"
    }
    Invoke-StudioCargo -Arguments @('clippy','--locked','--all-targets','--all-features','--','-D','warnings')
    Invoke-StudioCargo -Arguments @('test','--locked')
    Invoke-StudioCargo -Arguments @('test','--locked','--release')
    Invoke-StudioCargo -Arguments @('build','--locked','--release')
    $exe = Join-Path $out 'hren-studio.exe'
    if ($abi -eq 'gnu') { Copy-Item -LiteralPath $dll -Destination $out -Force }
    $version = (Get-Item -LiteralPath $exe).VersionInfo
    $package = $metadata.packages | Where-Object name -eq 'hren-studio'
    if ($version.ProductName -ne 'HREN Studio' -or
        $version.FileVersion -ne $package.version -or
        $version.LegalCopyright -ne (Get-Content COPYRIGHT -First 1) -or
        $version.Comments -notlike '*GPLv3 + Commercial License*') {
        throw 'Release resource metadata mismatch'
    }
    if ($Smoke) {
        $report = Join-Path $metadata.target_directory 'startup.txt'
        $process = Start-Process -FilePath $exe -WorkingDirectory $out -ArgumentList '--smoke' -WindowStyle Hidden -PassThru -RedirectStandardOutput $report
        if (-not $process.WaitForExit(45000)) { throw 'Timed out waiting for the renderer' }
        if ($process.ExitCode -ne 0 -or (Get-Content -LiteralPath $report -Raw) -notmatch 'HREN Studio ready') {
            throw 'The renderer did not initialize'
        }
    }
    Write-Output "Verified $($version.ProductName) $($version.FileVersion) for $abi"
} finally {
    $env:PATH = $previousPath
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $previousLinker
    Pop-Location
}
