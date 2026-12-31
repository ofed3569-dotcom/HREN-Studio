# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

# Integration test for a clean Windows profile. Only run it on locally built packages.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][string]$LogDirectory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Requires Windows x64 PowerShell 7.' }
$Path = (Resolve-Path -LiteralPath $Path).Path
if ($Path -notmatch 'HREN-Studio-\d+\.\d+\.\d+-win64\.msi$' -or
    (Get-FileHash -LiteralPath $Path).Hash -ne $ExpectedSha256) { throw 'Unexpected installer.' }
$dest = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs/HREN Studio'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'HREN Studio.lnk'
$components = 'HKCU:\Software\HREN Studio\Installer\Components'
$identity = Join-Path $dest 'HREN-Identity.exe'
$store = 'Cert:\CurrentUser\HRENStudio'
$keyName = 'HRENStudio.Identity.v1.2f42d850-1565-4531-ab2d-7af8f30b12e4'
function Test-StudioKey {
    [Security.Cryptography.CngKey]::Exists($keyName, [Security.Cryptography.CngProvider]::MicrosoftSoftwareKeyStorageProvider)
}

function Get-StudioIdentities {
    if (Test-Path -LiteralPath $store) {
        Get-ChildItem -LiteralPath $store
    }
}
foreach ($place in @($dest, $shortcut, $components, $LogDirectory)) {
    if (Test-Path -LiteralPath $place) { throw 'Use an unused log folder and a Windows profile without Studio installed.' }
}
if ((Test-StudioKey) -or @(Get-StudioIdentities).Count) { throw 'A personal Studio certificate already exists. Use a clean test account.' }
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
if (Test-Path -LiteralPath $uninstall) {
    $installed = Get-ChildItem -LiteralPath $uninstall | Where-Object { $_.GetValue('DisplayName') -eq 'HREN Studio' }
    if ($installed) { throw 'Studio is already registered for this user.' }
}

$LogDirectory = (New-Item -ItemType Directory -Path $LogDirectory).FullName
function Invoke-StudioInstaller([string]$Action, [string]$Label) {
    $log = Join-Path $LogDirectory "$Label.log"
    $process = Start-Process -FilePath "$env:SystemRoot/System32/msiexec.exe" -WindowStyle Hidden -PassThru -Wait `
        -ArgumentList @($Action, ('"' + $Path + '"'), '/qn', '/norestart', '/L*V', ('"' + $log + '"'))
    if ($process.ExitCode -ne 0) { throw "Windows Installer $Label failed ($($process.ExitCode)). See $log." }
    Write-Output "Windows Installer $Label passed."
}
function Confirm-StudioBinding {
    foreach ($place in @("$dest/HREN-Studio.exe","$dest/WebView2Loader.dll",$identity,$components,$shortcut)) {
        if (!(Test-Path -LiteralPath $place)) { throw "Missing installed item $place" }
    }
    $shell = New-Object -ComObject WScript.Shell
    try {
        $link = $shell.CreateShortcut($shortcut)
        try {
            if ($link.TargetPath -ne (Join-Path $dest 'HREN-Studio.exe') -or $link.Arguments) {
                throw 'Unexpected Start menu shortcut target.'
            }
        } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($link) }
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell) }
    $check = Start-Process -FilePath $identity -ArgumentList '--verify' -PassThru -Wait -WindowStyle Hidden
    if ($check.ExitCode -ne 0) { throw "Installation identity check failed ($($check.ExitCode))." }
    $certs = @(Get-StudioIdentities)
    if ($certs.Count -ne 1 -or $certs[0].NotAfter -le (Get-Date)) { throw 'Personal certificate missing or invalid.' }
    if ($certs[0].HasPrivateKey -or $certs[0].Subject -ne 'CN=HREN Studio Local Installation Identity') {
        throw 'Unexpected certificate binding or subject.'
    }
    $key = [Security.Cryptography.CngKey]::Open($keyName)
    try {
        if ($key.IsMachineKey -or $key.ExportPolicy -ne [Security.Cryptography.CngExportPolicies]::None -or
            $key.Algorithm -ne [Security.Cryptography.CngAlgorithm]::ECDsaP256) { throw 'Unexpected installation key policy.' }
    } finally { $key.Dispose() }
    $thumb = $certs[0].Thumbprint
    foreach ($scope in @('CurrentUser','LocalMachine')) {
        foreach ($name in @('Root','TrustedPublisher','My')) {
            if (Test-Path -LiteralPath "Cert:\$scope\$name\$thumb") { throw 'Identity registered in an unexpected store.' }
        }
    }
    return $thumb
}

$created = $false
try {
    Invoke-StudioInstaller '/i' 'install'
    $created = $true
    $first = Confirm-StudioBinding
    $boot = Join-Path $LogDirectory 'boot.txt'
    $app = Start-Process -FilePath "$dest/HREN-Studio.exe" -WorkingDirectory $dest -ArgumentList '--smoke' `
        -WindowStyle Hidden -PassThru -RedirectStandardOutput $boot
    if (!$app.WaitForExit(60000) -or $app.ExitCode -ne 0 -or (Get-Content $boot -Raw) -notmatch 'HREN Studio ready') {
        throw 'Installed application failed to start.'
    }
    Write-Output 'Installed WebView2 application initialized.'
    Invoke-StudioInstaller '/fa' 'repair'
    if ((Confirm-StudioBinding) -ne $first) { throw 'Repair unexpectedly rotated the identity.' }
    Write-Output 'Local challenge and repair continuity verified without a trust change.'
} finally {
    if ($created) { Invoke-StudioInstaller '/x' 'uninstall' }
}
if ((Test-Path -LiteralPath $dest) -or (Test-Path -LiteralPath $shortcut) -or
    (Test-Path -LiteralPath $components) -or (Test-StudioKey) -or @(Get-StudioIdentities).Count) {
    throw 'The test installation did not clean up its files, components, shortcut or identity.'
}
Write-Output 'Verified per-user MSI lifecycle and cleanup.'
