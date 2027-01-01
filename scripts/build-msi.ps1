# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ApplicationDirectory,
    [Parameter(Mandatory)][string]$IdentityExecutable,
    [Parameter(Mandatory)][string]$OutputFile,
    [ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')][string]$Version = '0.4.0'
)
$ErrorActionPreference = 'Stop'
if (![Environment]::Is64BitProcess -or !$IsWindows) { throw 'Use x64 PowerShell 7 on Windows.' }
$parts = $Version.Split('.') | ForEach-Object { [int]$_ }
if ($parts[0] -gt 255 -or $parts[1] -gt 255 -or $parts[2] -gt 65535) { throw 'Version exceeds Windows Installer limits.' }
$ApplicationDirectory = (Resolve-Path -LiteralPath $ApplicationDirectory).Path
$IdentityExecutable = (Resolve-Path -LiteralPath $IdentityExecutable).Path
$OutputFile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputFile)
if ([IO.Path]::GetExtension($OutputFile) -ne '.msi' -or (Test-Path -LiteralPath $OutputFile)) { throw 'Choose a new MSI output file.' }
if (!(Test-Path -LiteralPath (Split-Path -Parent $OutputFile) -PathType Container)) { throw 'The output directory must exist.' }

# File and component identifiers are stable between versions. The long name is the installed name.
$payload = @(
    @{ Id='FApp'; Path='HREN-Studio.exe'; Name='HRENSTU.EXE|HREN-Studio.exe'; Dir='HrenInstallFolder' },
    @{ Id='FLoader'; Path='WebView2Loader.dll'; Name='WEBVIEW2.DLL|WebView2Loader.dll'; Dir='HrenInstallFolder' },
    @{ Id='FAuthors'; Path='AUTHORS.md'; Name='AUTHORS.MD|AUTHORS.md'; Dir='HrenInstallFolder' },
    @{ Id='FCommercial'; Path='COMMERCIAL.md'; Name='COMMERCI.MD|COMMERCIAL.md'; Dir='HrenInstallFolder' },
    @{ Id='FCopyright'; Path='COPYRIGHT'; Name='COPYRIGH|COPYRIGHT'; Dir='HrenInstallFolder' },
    @{ Id='FLicense'; Path='LICENSE'; Name='LICENSE'; Dir='HrenInstallFolder' },
    @{ Id='FSource'; Path='SOURCE.txt'; Name='SOURCE.TXT|SOURCE.txt'; Dir='HrenInstallFolder' },
    @{ Id='FCommercialLicense'; Path='LICENSES/LicenseRef-HREN-Commercial.txt'; Name='LICENSER.TXT|LicenseRef-HREN-Commercial.txt'; Dir='HrenLicensesFolder' },
    @{ Id='FNotices'; Path='THIRD-PARTY-NOTICES.txt'; Name='THIRDPAR.TXT|THIRD-PARTY-NOTICES.txt'; Dir='HrenInstallFolder' },
    @{ Id='FIdentity'; Path='HREN-Identity.exe'; Name='HRENID.EXE|HREN-Identity.exe'; Dir='HrenInstallFolder'; External=$true }
)
$expectedApp = @($payload | Where-Object { !$_.External } | ForEach-Object Path)
$entries = @(Get-ChildItem -LiteralPath $ApplicationDirectory -Recurse -Force)
foreach ($entry in $entries) {
    $relative = [IO.Path]::GetRelativePath($ApplicationDirectory,$entry.FullName).Replace('\','/')
    if (($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        ($entry.PSIsContainer -and $relative -cne 'LICENSES') -or
        (!$entry.PSIsContainer -and $relative -cnotin $expectedApp)) { throw 'Unexpected application payload entry.' }
}
if (@($entries | Where-Object { !$_.PSIsContainer }).Count -ne $expectedApp.Count) { throw 'Application payload is incomplete.' }
if ((Get-Item -LiteralPath $IdentityExecutable).PSIsContainer) { throw 'Identity executable must be a file.' }

function Stable-Guid {
    param([string]$Name)
    $bytes = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("HREN Studio MSI 2026|$Name"))
    $bytes[6] = ($bytes[6] -band 15) -bor 80
    $bytes[8] = ($bytes[8] -band 63) -bor 128
    $hex = [Convert]::ToHexString($bytes[0..15])
    return "{$($hex.Substring(0,8))-$($hex.Substring(8,4))-$($hex.Substring(12,4))-$($hex.Substring(16,4))-$($hex.Substring(20,12))}"
}

function New-Table {
    param([string]$Sql)
    $view = $database.OpenView($Sql)
    try { $view.Execute() } finally { $view.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view) }
}

function Add-Row {
    param([string]$Table, [object[]]$Values)
    $record = $installer.CreateRecord($Values.Count)
    $select = $database.OpenView('SELECT * FROM `' + $Table + '`')
    try {
        $columns = $select.ColumnInfo(0)
        try {
            if ($columns.FieldCount() -ne $Values.Count) { throw "Invalid row width for $Table." }
            $names = @(for ($i=1; $i -le $columns.FieldCount(); $i++) { '`' + $columns.StringData($i) + '`' })
        } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($columns) }
    } finally { $select.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($select) }
    $query = 'INSERT INTO `' + $Table + '` (' + ($names -join ',') + ') VALUES (' + ((@('?') * $Values.Count) -join ',') + ')'
    $view = $database.OpenView($query)
    try {
        for ($i=0; $i -lt $Values.Count; $i++) {
            if ($null -eq $Values[$i]) { continue }
            if ($Values[$i] -is [int]) { $record.IntegerData($i+1) = $Values[$i] }
            else { $record.StringData($i+1) = [string]$Values[$i] }
        }
        $view.Execute($record)
    } finally {
        $view.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record)
    }
}

function Add-Stream {
    param([string]$Table,[string]$Name,[string]$File)
    $record = $installer.CreateRecord(2)
    $record.StringData(1) = $Name
    $record.SetStream(2,$File)
    $view = $database.OpenView('INSERT INTO `' + $Table + '` (`Name`,`Data`) VALUES (?,?)')
    try { $view.Execute($record) } finally {
        $view.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record)
    }
}

$temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
$stage = Join-Path $temporaryRoot ('hren-msi-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
$database = $null
$installer = $null
try {
    foreach ($file in $payload) {
        $source = if ($file.External) { $IdentityExecutable } else { Join-Path $ApplicationDirectory $file.Path }
        Copy-Item -LiteralPath $source -Destination (Join-Path $stage $file.Id)
    }
    $ddf = @('.OPTION EXPLICIT','.Set CabinetNameTemplate=payload.cab','.Set DiskDirectoryTemplate=.',
        '.Set Cabinet=on','.Set Compress=on','.Set CompressionType=MSZIP','.Set MaxDiskSize=0',
        '.Set InfFileName=payload.inf','.Set RptFileName=payload.rpt') + @($payload | ForEach-Object { '"' + $_.Id + '"' })
    Set-Content -LiteralPath "$stage/payload.ddf" -Value $ddf -Encoding ascii
    Push-Location -LiteralPath $stage
    try {
        & "$env:SystemRoot/System32/makecab.exe" /F payload.ddf | Out-Null
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath "$stage/payload.cab" -PathType Leaf)) { throw 'Cabinet creation failed.' }
    } finally { Pop-Location }

    $installer = New-Object -ComObject WindowsInstaller.Installer
    $msi = Join-Path $stage 'studio.msi'
    $database = $installer.OpenDatabase($msi,3)
    New-Table 'CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` CHAR(0) LOCALIZABLE PRIMARY KEY `Property`)'
    New-Table 'CREATE TABLE `Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Directory`)'
    New-Table 'CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)'
    New-Table 'CREATE TABLE `Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)'
    New-Table 'CREATE TABLE `FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`,`Component_`)'
    New-Table 'CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)'
    New-Table 'CREATE TABLE `MsiFileHash` (`File_` CHAR(72) NOT NULL, `Options` SHORT NOT NULL, `HashPart1` LONG NOT NULL, `HashPart2` LONG NOT NULL, `HashPart3` LONG NOT NULL, `HashPart4` LONG NOT NULL PRIMARY KEY `File_`)'
    New-Table 'CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)'
    New-Table 'CREATE TABLE `Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, `Name` CHAR(255) LOCALIZABLE, `Value` CHAR(0) LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)'
    New-Table 'CREATE TABLE `Shortcut` (`Shortcut` CHAR(72) NOT NULL, `Directory_` CHAR(72) NOT NULL, `Name` CHAR(128) NOT NULL LOCALIZABLE, `Component_` CHAR(72) NOT NULL, `Target` CHAR(72) NOT NULL, `Arguments` CHAR(255), `Description` CHAR(255) LOCALIZABLE, `Hotkey` SHORT, `Icon_` CHAR(72), `IconIndex` SHORT, `ShowCmd` SHORT, `WkDir` CHAR(72), `DisplayResourceDLL` CHAR(255), `DisplayResourceId` SHORT, `DescriptionResourceDLL` CHAR(255), `DescriptionResourceId` SHORT PRIMARY KEY `Shortcut`)'
    New-Table 'CREATE TABLE `Binary` (`Name` CHAR(72) NOT NULL, `Data` OBJECT NOT NULL PRIMARY KEY `Name`)'
    New-Table 'CREATE TABLE `CustomAction` (`Action` CHAR(72) NOT NULL, `Type` SHORT NOT NULL, `Source` CHAR(72), `Target` CHAR(255), `ExtendedType` LONG PRIMARY KEY `Action`)'
    New-Table 'CREATE TABLE `LaunchCondition` (`Condition` CHAR(255) NOT NULL, `Description` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Condition`)'
    New-Table 'CREATE TABLE `Upgrade` (`UpgradeCode` CHAR(38) NOT NULL, `VersionMin` CHAR(20), `VersionMax` CHAR(20), `Language` CHAR(255), `Attributes` LONG NOT NULL, `Remove` CHAR(255), `ActionProperty` CHAR(72) NOT NULL PRIMARY KEY `UpgradeCode`,`VersionMin`,`VersionMax`,`Language`,`Attributes`)'
    New-Table 'CREATE TABLE `InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)'
    New-Table 'CREATE TABLE `InstallUISequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)'
    New-Table 'CREATE TABLE `TextStyle` (`TextStyle` CHAR(72) NOT NULL, `FaceName` CHAR(32) NOT NULL LOCALIZABLE, `Size` SHORT NOT NULL, `Color` LONG, `StyleBits` SHORT PRIMARY KEY `TextStyle`)'
    New-Table 'CREATE TABLE `Dialog` (`Dialog` CHAR(72) NOT NULL, `HCentering` SHORT NOT NULL, `VCentering` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG NOT NULL, `Title` CHAR(128) NOT NULL LOCALIZABLE, `Control_First` CHAR(50) NOT NULL, `Control_Default` CHAR(50), `Control_Cancel` CHAR(50) PRIMARY KEY `Dialog`)'
    New-Table 'CREATE TABLE `Control` (`Dialog_` CHAR(72) NOT NULL, `Control` CHAR(50) NOT NULL, `Type` CHAR(20) NOT NULL, `X` SHORT NOT NULL, `Y` SHORT NOT NULL, `Width` SHORT NOT NULL, `Height` SHORT NOT NULL, `Attributes` LONG, `Property` CHAR(50), `Text` CHAR(0) LOCALIZABLE, `Control_Next` CHAR(50), `Help` CHAR(50) LOCALIZABLE PRIMARY KEY `Dialog_`,`Control`)'
    New-Table 'CREATE TABLE `ControlEvent` (`Dialog_` CHAR(72) NOT NULL, `Control_` CHAR(50) NOT NULL, `Event` CHAR(50) NOT NULL, `Argument` CHAR(255) NOT NULL, `Condition` CHAR(255), `Ordering` SHORT PRIMARY KEY `Dialog_`,`Control_`,`Event`,`Argument`,`Condition`)'

    $productCode = Stable-Guid "Product $Version"
    $upgradeCode = Stable-Guid 'Upgrade'
    foreach ($property in @(
        @('ProductCode',$productCode), @('UpgradeCode',$upgradeCode), @('ProductName','HREN Studio'),
        @('ProductVersion',$Version), @('ProductLanguage','1033'), @('Manufacturer','me@olegfed.ru'),
        @('MSIINSTALLPERUSER','1'), @('INSTALLLEVEL','1'), @('ARPNOMODIFY','1'),
        @('ARPCOMMENTS','HREN Studio for this Windows user'), @('DefaultUIFont','HrenFont'),
        @('SecureCustomProperties','OLDPRODUCTS;NEWERPRODUCTS')
    )) { Add-Row Property $property }
    foreach ($dir in @(
        @('TARGETDIR',$null,'SourceDir'), @('LocalAppDataFolder','TARGETDIR','.'),
        @('HrenProgramsFolder','LocalAppDataFolder','Programs'),
        @('HrenInstallFolder','HrenProgramsFolder','HRENSTU~1|HREN Studio'),
        @('HrenLicensesFolder','HrenInstallFolder','LICENSES'), @('ProgramMenuFolder','TARGETDIR','.')
    )) { Add-Row Directory $dir }
    Add-Row Feature @('Main',$null,'HREN Studio','Local application and personal Windows identity',1,1,'HrenInstallFolder',0)
    $sequence = 0
    foreach ($file in $payload) {
        $sequence++
        $component = 'C' + $file.Id
        $registry = 'R' + $file.Id
        Add-Row Component @($component,(Stable-Guid "Component $($file.Id)"),$file.Dir,260,$null,$registry)
        Add-Row FeatureComponents @('Main',$component)
        Add-Row Registry @($registry,1,'Software\HREN Studio\Installer\Components',$file.Id,'1',$component)
        $path = Join-Path $stage $file.Id
        $size = (Get-Item -LiteralPath $path).Length
        if ($size -gt [int]::MaxValue) { throw 'MSI payload file exceeds size limit.' }
        $fileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
        $numericVersion = if ($fileVersion.FileVersion) {
            "$($fileVersion.FileMajorPart).$($fileVersion.FileMinorPart).$($fileVersion.FileBuildPart).$($fileVersion.FilePrivatePart)"
        } else { $null }
        Add-Row File @($file.Id,$component,$file.Name,[int]$size,$numericVersion,$null,16896,$sequence)
        if (!$numericVersion) {
            $h = $installer.FileHash($path,0)
            try { Add-Row MsiFileHash @($file.Id,0,[int]$h.IntegerData(1),[int]$h.IntegerData(2),[int]$h.IntegerData(3),[int]$h.IntegerData(4)) }
            finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($h) }
        }
    }
    Add-Row Component @('CShortcut',(Stable-Guid 'Component Shortcut'),'ProgramMenuFolder',260,$null,'RShortcut')
    Add-Row FeatureComponents @('Main','CShortcut')
    Add-Row Registry @('RShortcut',1,'Software\HREN Studio\Installer\Components','Shortcut','1','CShortcut')
    Add-Row Shortcut @('HrenShortcut','ProgramMenuFolder','HRENSTU~1|HREN Studio','CShortcut','[#FApp]',$null,'HREN Studio',$null,$null,$null,1,'HrenInstallFolder',$null,$null,$null,$null)
    Add-Row Media @(1,$sequence,$null,'#payload.cab',$null,$null)
    Add-Stream '_Streams' 'payload.cab' "$stage/payload.cab"
    Add-Stream 'Binary' 'IdentityBinary' "$stage/FIdentity"

    Add-Row LaunchCondition @('NOT ALLUSERS','This package installs only for the current Windows user.')
    Add-Row LaunchCondition @('VersionNT64','HREN Studio requires 64-bit Windows.')
    Add-Row LaunchCondition @('NOT NEWERPRODUCTS','A newer HREN Studio version is already installed.')
    Add-Row Upgrade @($upgradeCode,$null,$Version,$null,0,$null,'OLDPRODUCTS')
    Add-Row Upgrade @($upgradeCode,$Version,$null,$null,2,$null,'NEWERPRODUCTS')
    $nonce = [guid]::NewGuid().ToString('N')
    Add-Row CustomAction @('HrenSetTransaction',51,'HrenTransaction',"$nonce|[CLIENTPROCESSID]|[Date]|[Time]",$null)
    Add-Row CustomAction @('HrenRollbackInstall',1282,'IdentityBinary','--rollback-install "[HrenTransaction]"',$null)
    Add-Row CustomAction @('HrenInstall',1026,'IdentityBinary','--install "[HrenTransaction]"',$null)
    Add-Row CustomAction @('HrenCommitInstall',1538,'IdentityBinary','--commit-install "[HrenTransaction]"',$null)
    Add-Row CustomAction @('HrenCommitRemove',1538,'IdentityBinary','--remove',$null)
    $installCondition = 'NOT (REMOVE~="ALL")'
    foreach ($action in @(
        @('FindRelatedProducts',$null,25), @('LaunchConditions',$null,100), @('CostInitialize',$null,800),
        @('FileCost',$null,900), @('CostFinalize',$null,1000), @('InstallValidate',$null,1400),
        @('InstallInitialize',$null,1500), @('RemoveExistingProducts','OLDPRODUCTS',1550),
        @('ProcessComponents',$null,1600), @('UnpublishFeatures',$null,1800), @('RemoveRegistryValues',$null,2600),
        @('RemoveShortcuts',$null,3200), @('RemoveFiles',$null,3500), @('RemoveFolders',$null,3600),
        @('CreateFolders',$null,3700), @('HrenSetTransaction',$installCondition,3900),
        @('InstallFiles',$null,4000), @('HrenRollbackInstall',$installCondition,4010),
        @('HrenInstall',$installCondition,4020), @('HrenCommitInstall',$installCondition,4030),
        @('HrenCommitRemove','REMOVE~="ALL" AND NOT UPGRADINGPRODUCTCODE',4040),
        @('CreateShortcuts',$null,4500), @('WriteRegistryValues',$null,5000),
        @('RegisterUser',$null,6000), @('RegisterProduct',$null,6100), @('PublishFeatures',$null,6300),
        @('PublishProduct',$null,6400), @('InstallFinalize',$null,6600)
    )) { Add-Row InstallExecuteSequence $action }
    foreach ($action in @(
        @('FindRelatedProducts',$null,25), @('LaunchConditions',$null,100), @('CostInitialize',$null,800),
        @('FileCost',$null,900), @('CostFinalize',$null,1000), @('HrenWelcome','NOT Installed',1100), @('ExecuteAction',$null,1300)
    )) { Add-Row InstallUISequence $action }
    Add-Row TextStyle @('HrenFont','Segoe UI',9,0,0)
    Add-Row Dialog @('HrenWelcome',50,50,370,160,3,'HREN Studio','Install','Install','Cancel')
    Add-Row Control @('HrenWelcome','Notice','Text',20,17,330,96,3,$null,
        'HREN Studio installs for your Windows account. Setup creates a personal certificate and private key on this account for local identity. The Windows trust store is not modified. Removing the application removes its own identity, and preserves your projects.',$null,$null)
    Add-Row Control @('HrenWelcome','Install','PushButton',211,130,65,18,3,$null,'Install','Cancel',$null)
    Add-Row Control @('HrenWelcome','Cancel','PushButton',284,130,65,18,3,$null,'Cancel','Install',$null)
    Add-Row ControlEvent @('HrenWelcome','Install','EndDialog','Return','1',1)
    Add-Row ControlEvent @('HrenWelcome','Cancel','EndDialog','Exit','1',1)
    $summary = $database.SummaryInformation(20)
    try {
        $summary.Property(1) = 1252
        $summary.Property(2) = 'Installation Database'
        $summary.Property(3) = 'HREN Studio'
        $summary.Property(4) = 'me@olegfed.ru'
        $summary.Property(7) = 'x64;1033'
        $summary.Property(9) = [guid]::NewGuid().ToString('B').ToUpperInvariant()
        $summary.Property(14) = 500
        $summary.Property(15) = 10
        $summary.Property(18) = 'HREN Studio'
        $summary.Persist()
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($summary) }
    $database.Commit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database)
    $database = $null
    Copy-Item -LiteralPath $msi -Destination $OutputFile
    Write-Output "Built HREN Studio $Version per-user installer."
} finally {
    if ($database) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database) }
    if ($installer) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer) }
    if ([IO.Path]::GetFullPath($stage).StartsWith($temporaryRoot + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -and
        (Split-Path -Leaf $stage) -match '^hren-msi-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
