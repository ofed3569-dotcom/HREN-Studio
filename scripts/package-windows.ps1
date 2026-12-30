# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [string]$OutputDirectory,
    [switch]$Smoke
)

$ErrorActionPreference = 'Stop'
if ($OutputDirectory) { $OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory) }

function Get-StudioRevision {
    $revision = git rev-parse --verify HEAD
    if ($LASTEXITCODE) { throw 'Packaging requires a Git checkout.' }
    $status = git status --porcelain --untracked-files=all
    if ($LASTEXITCODE -or $status) { throw 'Commit or set aside local changes before packaging.' }
    return $revision
}

Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    $head = Get-StudioRevision
    $prefix = git rev-parse --show-prefix
    if ($LASTEXITCODE -or $prefix) { throw 'The Studio directory must be the repository root.' }
    $meta = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read package version.' }
    $version = ($meta.packages | Where-Object name -eq 'hren-studio').version
    if (!$version) { throw 'Studio package not found.' }
    $base = "HREN-Studio-$version-win64"
    if (!$OutputDirectory) { $OutputDirectory = Join-Path $meta.target_directory "dist/$version" }
    if (Test-Path -LiteralPath $OutputDirectory) { throw 'Choose a new output directory.' }

    node tests/check-ui.cjs
    if ($LASTEXITCODE) { throw 'UI or distribution tests failed.' }
    & "$PSScriptRoot/check-windows.ps1" -ExpectedAbi gnu -Smoke:$Smoke
    if ($head -ne (Get-StudioRevision)) { throw 'Revision changed during verification.' }

    $stage = Join-Path $meta.target_directory ('package-' + [guid]::NewGuid().ToString())
    $app = Join-Path $stage $base
    $release = Join-Path $meta.target_directory 'release'
    New-Item -ItemType Directory -Path "$app/LICENSES" -Force | Out-Null
    Copy-Item -LiteralPath "$release/hren-studio.exe" -Destination "$app/HREN-Studio.exe"
    Copy-Item -LiteralPath "$release/WebView2Loader.dll" -Destination $app
    foreach ($file in @('AUTHORS.md','COMMERCIAL.md','COPYRIGHT','LICENSE','SOURCE.txt',
            'LICENSES/LicenseRef-HREN-Commercial.txt','THIRD-PARTY-NOTICES.txt')) {
        Copy-Item -LiteralPath $file -Destination "$app/$file"
    }
    $srcZip = Join-Path $stage "hren-studio-$version-source.zip"
    $winZip = Join-Path $stage "$base.zip"
    $tree = git rev-parse "$head^{tree}"
    if ($LASTEXITCODE) { throw 'Cannot identify the source tree.' }
    git archive --format=zip --prefix=hren-studio/ --output="$srcZip" $tree
    if ($LASTEXITCODE) { throw 'Source archive failed.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($app, $winZip, 'Optimal', $true)
    $sums = foreach ($path in @($srcZip, $winZip)) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $(Split-Path -Leaf $path)"
    }
    if ($head -ne (Get-StudioRevision)) { throw 'Revision changed while staging.' }
    New-Item -ItemType Directory -Path $OutputDirectory | Out-Null
    Copy-Item -LiteralPath $srcZip,$winZip -Destination $OutputDirectory
    Set-Content -LiteralPath "$OutputDirectory/SHA256SUMS.txt" -Value $sums -Encoding ascii
    Write-Output "Packaged revision $head in $OutputDirectory"
} finally {
    Pop-Location
}
