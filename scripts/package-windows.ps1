# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [string]$OutputDirectory,
    [switch]$Smoke,
    [switch]$Preview,
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string]$SigningThumbprint,
    [uri]$TimestampServer
)

$ErrorActionPreference = 'Stop'
if ($OutputDirectory) { $OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory) }
if ($TimestampServer -and (!$SigningThumbprint -or !$TimestampServer.IsAbsoluteUri -or $TimestampServer.Scheme -ne 'https')) {
    throw 'TimestampServer requires SigningThumbprint and an explicit HTTPS URL.'
}

function Set-StudioSignature {
    param([string]$Path)
    $certificates = @(foreach ($store in @('CurrentUser','LocalMachine')) {
        Get-Item -LiteralPath "Cert:\$store\My\$SigningThumbprint" -ErrorAction SilentlyContinue
    })
    $certificates = @($certificates | Where-Object { $_.HasPrivateKey -and
        $_.NotBefore -le (Get-Date) -and $_.NotAfter -ge (Get-Date) -and
        ($_.Extensions | Where-Object {
            $_ -is [Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension] -and
            ($_.EnhancedKeyUsages | Where-Object Value -eq '1.3.6.1.5.5.7.3.3')
        }) })
    if ($certificates.Count -ne 1) { throw 'The requested valid Code Signing certificate with a private key was not uniquely available.' }
    # Check the existing local trust chain without downloading certificates or CRLs.
    $chain = [Security.Cryptography.X509Certificates.X509Chain]::new()
    try {
        $chain.ChainPolicy.DisableCertificateDownloads = $true
        $chain.ChainPolicy.RevocationMode = [Security.Cryptography.X509Certificates.X509RevocationMode]::Offline
        [void]$chain.ChainPolicy.ApplicationPolicy.Add([Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3'))
        if (!$chain.Build($certificates[0])) { throw 'The requested certificate did not pass the offline Code Signing trust check.' }
    } finally { $chain.Dispose() }
    $parameters = @{ LiteralPath = $Path; Certificate = $certificates[0]; HashAlgorithm = 'SHA256' }
    if ($TimestampServer) { $parameters.TimestampServer = $TimestampServer.AbsoluteUri }
    $signature = Set-AuthenticodeSignature @parameters
    if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate -or
        $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint -or
        ($TimestampServer -and !$signature.TimeStamperCertificate)) {
        throw 'The requested Authenticode signature or timestamp was not verified.'
    }
}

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
    & "$PSScriptRoot/check-windows.ps1" -ExpectedAbi gnu -Smoke:$Smoke -Preview:$Preview
    if ($head -ne (Get-StudioRevision)) { throw 'Revision changed during verification.' }

    $stage = Join-Path $meta.target_directory ('package-' + [guid]::NewGuid().ToString())
    $app = Join-Path $stage $base
    $release = Join-Path $meta.target_directory 'release'
    New-Item -ItemType Directory -Path "$app/LICENSES" -Force | Out-Null
    Copy-Item -LiteralPath "$release/hren-studio.exe" -Destination "$app/HREN-Studio.exe"
    if ($SigningThumbprint) { Set-StudioSignature -Path "$app/HREN-Studio.exe" }
    Copy-Item -LiteralPath "$release/WebView2Loader.dll" -Destination $app
    foreach ($file in @('AUTHORS.md','COMMERCIAL.md','COPYRIGHT','LICENSE','SOURCE.txt',
            'LICENSES/LicenseRef-HREN-Commercial.txt','THIRD-PARTY-NOTICES.txt')) {
        Copy-Item -LiteralPath $file -Destination "$app/$file"
    }
    $bundle = Join-Path $stage 'bundle'
    New-Item -ItemType Directory -Path $bundle | Out-Null
    $srcZip = Join-Path $bundle "hren-studio-$version-source.zip"
    $winZip = Join-Path $bundle "$base.zip"
    $msi = Join-Path $bundle "$base.msi"
    $identity = Join-Path $stage 'HREN-Identity.exe'
    & "$PSScriptRoot/build-identity.ps1" -OutputFile $identity -Version $version
    if ($SigningThumbprint) { Set-StudioSignature -Path $identity }
    & "$PSScriptRoot/build-msi.ps1" -ApplicationDirectory $app -IdentityExecutable $identity -OutputFile $msi -Version $version
    if ($SigningThumbprint) { Set-StudioSignature -Path $msi }
    $tree = git rev-parse "$head^{tree}"
    if ($LASTEXITCODE) { throw 'Cannot identify the source tree.' }
    git archive --format=zip --prefix=hren-studio/ --output="$srcZip" $tree
    if ($LASTEXITCODE) { throw 'Source archive failed.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($app, $winZip, 'Optimal', $true)
    $sums = foreach ($path in @($srcZip, $winZip, $msi)) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $(Split-Path -Leaf $path)"
    }
    if ($head -ne (Get-StudioRevision)) { throw 'Revision changed while staging.' }
    Set-Content -LiteralPath "$bundle/SHA256SUMS.txt" -Value $sums -Encoding ascii
    $verification = @{ Directory = $bundle; Revision = $head; IdentityExecutable = $identity }
    if ($SigningThumbprint) { $verification.SigningThumbprint = $SigningThumbprint }
    & "$PSScriptRoot/verify-release.ps1" @verification
    New-Item -ItemType Directory -Path $OutputDirectory | Out-Null
    Copy-Item -LiteralPath $srcZip,$winZip,$msi,"$bundle/SHA256SUMS.txt" -Destination $OutputDirectory
    $verification.Directory = $OutputDirectory
    & "$PSScriptRoot/verify-release.ps1" @verification
    Write-Output "Packaged revision $head in $OutputDirectory"
} finally {
    Pop-Location
}
