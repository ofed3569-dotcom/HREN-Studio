# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

# Integration test for a clean Windows profile. Only run it on locally built packages.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][string]$LogDirectory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedSha256,
    [string]$PreviousPath,
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$PreviousSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Requires Windows x64 PowerShell 7.' }
function Get-TestInstallerVersion([string]$InstallerPath, [string]$Digest) {
    $filename = Split-Path -Leaf $InstallerPath
    $match = [regex]::Match($filename, '^HREN-Studio-(\d+\.\d+\.\d+)-win64\.msi$')
    if (!$match.Success -or (Get-FileHash -LiteralPath $InstallerPath).Hash -ne $Digest) {
        throw 'Unexpected installer.'
    }
    return [version]$match.Groups[1].Value
}
# MSI products registered for a user need not appear directly in HKCU's
# uninstall list. Query the Windows Installer registration for these exact codes.
function Get-InstallerProductCode([string]$Package) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = $view = $record = $null
    try {
        $database = $installer.OpenDatabase($Package, 0)
        $view = $database.OpenView("SELECT ``Value`` FROM ``Property`` WHERE ``Property`` = 'ProductCode'")
        [void]$view.Execute()
        $record = $view.Fetch()
        $code = $record.StringData(1)
        if ($code -notmatch '^\{[0-9A-Fa-f-]{36}\}$') { throw 'Invalid installer product code.' }
        return $code
    } finally {
        if ($record) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record) }
        if ($view) { [void]$view.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view) }
        if ($database) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database) }
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
    }
}
function Get-RegisteredStudioProduct([string]$Code) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    try {
        $state = [int]$installer.ProductState($Code)
        $registeredVersion = if ($state -eq 5) { [version]$installer.ProductInfo($Code, 'VersionString') } else { $null }
        return @{ State=$state; Version=$registeredVersion }
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer) }
}
$Path = (Resolve-Path -LiteralPath $Path).Path
$version = Get-TestInstallerVersion $Path $ExpectedSha256
$product = Get-InstallerProductCode $Path
$previousProduct = $null
if ([bool]$PreviousPath -ne [bool]$PreviousSha256) { throw 'Specify both the previous installer and its SHA-256.' }
if ($PreviousPath) {
    $PreviousPath = (Resolve-Path -LiteralPath $PreviousPath).Path
    if ((Get-TestInstallerVersion $PreviousPath $PreviousSha256) -ge $version) { throw 'Previous installer must be older.' }
    $previousProduct = Get-InstallerProductCode $PreviousPath
    if ($previousProduct -eq $product) { throw 'Versions must have separate product codes.' }
}
foreach ($code in @($product, $previousProduct) | Where-Object { $_ }) {
    if ((Get-RegisteredStudioProduct $code).State -ne -1) { throw 'Use an account without registered test packages.' }
}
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
function Invoke-StudioInstaller([string]$Action, [string]$Label, [string]$Package = $Path) {
    $log = Join-Path $LogDirectory "$Label.log"
    $process = Start-Process -FilePath "$env:SystemRoot/System32/msiexec.exe" -WindowStyle Hidden -PassThru -Wait `
        -ArgumentList @($Action, ('"' + $Package + '"'), '/qn', '/norestart', '/L*V', ('"' + $log + '"'))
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
$createdPrevious = $false
try {
    $previousThumb = $null
    if ($PreviousPath) {
        Invoke-StudioInstaller '/i' 'previous' $PreviousPath
        $createdPrevious = $true
        $previousThumb = Confirm-StudioBinding
    }
    Invoke-StudioInstaller '/i' 'install'
    $created = $true
    $first = Confirm-StudioBinding
    if ([version]((Get-Item -LiteralPath "$dest/HREN-Studio.exe").VersionInfo.ProductVersion) -ne $version) {
        throw 'Installed application version differs from the installer.'
    }
    $registration = Get-RegisteredStudioProduct $product
    if ($registration.State -ne 5 -or $registration.Version -ne $version) {
        throw 'Current product registration differs from the installer.'
    }
    if ($PreviousPath) {
        if ($previousThumb -ne $first) { throw 'Upgrade rotated the installation identity.' }
        if ((Get-RegisteredStudioProduct $previousProduct).State -ne -1) {
            throw 'The previous MSI product remains registered.'
        }
        Write-Output 'Previous version upgraded with the same installation identity.'
    }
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
    if ($created) {
        Invoke-StudioInstaller '/x' 'uninstall'
    } elseif ($createdPrevious) {
        # A failed upgrade rolls back to the previously installed version.
        Invoke-StudioInstaller '/x' 'uninstall-previous' $PreviousPath
    }
}
if ((Test-Path -LiteralPath $dest) -or (Test-Path -LiteralPath $shortcut) -or
    (Test-Path -LiteralPath $components) -or (Test-StudioKey) -or @(Get-StudioIdentities).Count) {
    throw 'The test installation did not clean up its files, components, shortcut or identity.'
}
if (Test-Path -LiteralPath $uninstall) {
    $remaining = @(Get-ChildItem -LiteralPath $uninstall | Where-Object { $_.GetValue('DisplayName') -eq 'HREN Studio' })
    if ($remaining.Count) { throw 'The test left a registered Studio product.' }
}
foreach ($code in @($product, $previousProduct) | Where-Object { $_ }) {
    if ((Get-RegisteredStudioProduct $code).State -ne -1) { throw 'A test product remains registered.' }
}
Write-Output 'Verified per-user MSI lifecycle and cleanup.'
