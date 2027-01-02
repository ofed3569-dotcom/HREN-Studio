# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [ValidateSet('gnu','msvc')][string]$ExpectedAbi,
    [switch]$Smoke,
    [switch]$Preview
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
$previousEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
$previousPreview = $env:HREN_PREVIEW
$previousView = $env:HREN_VIEW
$previousWalkthrough = $env:HREN_WALKTHROUGH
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
        # Match dlltool's PATH lookup even when multiple toolchains provide as.exe.
        $assembler = Get-Command as.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (!$assembler -and (Get-Command gcc.exe -CommandType Application -ErrorAction SilentlyContinue)) {
            $candidate = gcc.exe -print-prog-name=as
            if (!$LASTEXITCODE -and $candidate -and [IO.Path]::IsPathFullyQualified($candidate)) {
                $env:PATH = "$(Split-Path -Parent $candidate);$env:PATH"
                $assembler = Get-Command as.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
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
    # Cargo's encoded flags preserve arguments containing spaces. Keep caller flags
    # and remap the actual source, dependency, toolchain and build locations.
    [string[]]$flags = if ($previousEncodedFlags) { @($previousEncodedFlags.Split([char]31)) }
        elseif ($env:RUSTFLAGS) { @($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) } else { @() }
    $sysroot = rustc --print sysroot
    if ($LASTEXITCODE) { throw 'Cannot determine the Rust sysroot.' }
    $registry = $metadata.packages | Where-Object source | Select-Object -First 1
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } elseif ($registry) {
        Split-Path -Parent (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $registry.manifest_path))))
    } else { Join-Path $env:USERPROFILE '.cargo' }
    $mappings = @(
        @{ Root = $env:USERPROFILE; Name = 'home' }, @{ Root = $env:TEMP; Name = 'temp' },
        @{ Root = $env:TMP; Name = 'temp' }, @{ Root = $env:RUSTUP_HOME; Name = 'rustup' },
        @{ Root = $cargoHome; Name = 'cargo' }, @{ Root = $sysroot; Name = 'rust-toolchain' },
        @{ Root = $root; Name = 'workspace' }, @{ Root = $metadata.target_directory; Name = 'target' }
    ) | Where-Object { $_.Root } | Sort-Object { $_.Root.Length }
    foreach ($mapping in $mappings) {
        $absolute = [IO.Path]::GetFullPath($mapping.Root).TrimEnd('/','\')
        foreach ($variant in @($absolute.Replace('/','\'), $absolute.Replace('\','/'), "\\?\$($absolute.Replace('/','\'))") | Select-Object -Unique) {
            $flags += "--remap-path-prefix=$variant=$($mapping.Name)"
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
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
    $package = $metadata.packages | Where-Object name -eq 'hren-studio'
    & "$PSScriptRoot/verify-release.ps1" -ExecutablePath $exe -Version $package.version
    if ($Smoke) {
        $report = Join-Path $metadata.target_directory 'startup.txt'
        $process = Start-Process -FilePath $exe -WorkingDirectory $out -ArgumentList '--smoke' -WindowStyle Hidden -PassThru -RedirectStandardOutput $report
        if (-not $process.WaitForExit(45000)) { $process.Kill(); $process.WaitForExit(); throw 'Timed out waiting for the renderer' }
        if ($process.ExitCode -ne 0 -or (Get-Content -LiteralPath $report -Raw) -notmatch 'HREN Studio ready') {
            throw 'The renderer did not initialize'
        }
    }
    if ($Preview) {
        # Reuse the locked dependency build. Keep the executable under test separate
        # and restore the default Cargo binary before producing any archives.
        $previewRelease = Join-Path $metadata.target_directory ('preview-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $previewRelease | Out-Null
        $expectedHash = (Get-FileHash -LiteralPath $exe).Hash
        try {
            Invoke-StudioCargo -Arguments @('build','--locked','--release','--features','preview')
            Copy-Item -LiteralPath $exe -Destination $previewRelease
            if ($abi -eq 'gnu') { Copy-Item -LiteralPath $dll -Destination $previewRelease }
        } finally {
            Invoke-StudioCargo -Arguments @('build','--locked','--release')
        }
        if ((Get-FileHash -LiteralPath $exe).Hash -ne $expectedHash) { throw 'Default release binary changed after preview.' }
        $previewRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
        $previewDirectory = Join-Path $previewRoot ('hren-preview-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $previewDirectory | Out-Null
        $env:HREN_PREVIEW = $previewDirectory
        $env:HREN_VIEW = '1366x768x150'
        Remove-Item Env:HREN_WALKTHROUGH -ErrorAction SilentlyContinue
        $process = Start-Process -FilePath "$previewRelease/hren-studio.exe" -WorkingDirectory $previewRelease -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(180000)) { $process.Kill(); $process.WaitForExit(); throw 'In-process preview timed out.' }
        if ($process.ExitCode -ne 0) { throw 'In-process preview process failed.' }
        $reportFile = Join-Path $previewDirectory 'report.json'
        if (!(Test-Path -LiteralPath $reportFile -PathType Leaf)) { throw 'In-process preview report is missing.' }
        $report = Get-Content -LiteralPath $reportFile -Raw | ConvertFrom-Json
        $frames = @('home','builder','properties','experts','playground','active','settings','about','builder-ru',
            'experts-ru','wizard-ru','custom-ru','playground-ru','settings-ru','about-ru','home-ru',
            'variants','mixture','comparison','replies','gate-ru','checkpoints-ru','network-builder','network-experts','network-result','network-active','network-ru',
            'network-evaluation','text-flow-builder','text-flow-result','text-flow-evaluation','vision-setup','signal-profile','reply-data',
            'self-learning-profile','self-learning-quality')
        if ($report.ok -ne $true -or $null -eq $report.issues -or @($report.issues).Count -ne 0 -or
            ($report.frames -join ',') -cne ($frames -join ',') -or
            $report.width -lt 900 -or $report.height -lt 500 -or [math]::Abs($report.scale - 1.5) -gt 0.02) {
            Write-Output ($report | ConvertTo-Json -Depth 6 -Compress)
            throw 'In-process preview layout or workflow checks failed.'
        }
        foreach ($frame in $frames) {
            $image = Get-Item -LiteralPath "$previewDirectory/$frame.png"
            if ($image.Length -lt 32) { throw 'In-process preview frame is incomplete.' }
        }
        Write-Output 'Verified in-process preview at 1366x768, 150% scaling.'
    }
    Write-Output "Verified HREN Studio $($package.version) for $abi"
} finally {
    $env:PATH = $previousPath
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $previousLinker
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    $env:HREN_PREVIEW = $previousPreview
    $env:HREN_VIEW = $previousView
    $env:HREN_WALKTHROUGH = $previousWalkthrough
    Pop-Location
}
