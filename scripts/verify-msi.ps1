# Copyright (c) 2026 me@olegfed.ru
# SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ApplicationDirectory,
    [string]$IdentityExecutable,
    [Parameter(Mandatory)][string]$Path,
    [ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')][string]$Version = '0.5.0',
    [ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$SigningThumbprint
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use x64 PowerShell 7 on Windows.' }
$ApplicationDirectory = (Resolve-Path -LiteralPath $ApplicationDirectory).Path
if ($IdentityExecutable) { $IdentityExecutable = (Resolve-Path -LiteralPath $IdentityExecutable).Path }
$Path = (Resolve-Path -LiteralPath $Path).Path

$files = [ordered]@{
    FApp = @('HREN-Studio.exe','HRENSTU.EXE|HREN-Studio.exe','HrenInstallFolder')
    FLoader = @('WebView2Loader.dll','WEBVIEW2.DLL|WebView2Loader.dll','HrenInstallFolder')
    FAuthors = @('AUTHORS.md','AUTHORS.MD|AUTHORS.md','HrenInstallFolder')
    FCommercial = @('COMMERCIAL.md','COMMERCI.MD|COMMERCIAL.md','HrenInstallFolder')
    FCopyright = @('COPYRIGHT','COPYRIGH|COPYRIGHT','HrenInstallFolder')
    FLicense = @('LICENSE','LICENSE','HrenInstallFolder')
    FSource = @('SOURCE.txt','SOURCE.TXT|SOURCE.txt','HrenInstallFolder')
    FCommercialLicense = @('LICENSES/LicenseRef-HREN-Commercial.txt','LICENSER.TXT|LicenseRef-HREN-Commercial.txt','HrenLicensesFolder')
    FNotices = @('THIRD-PARTY-NOTICES.txt','THIRDPAR.TXT|THIRD-PARTY-NOTICES.txt','HrenInstallFolder')
    FIdentity = @('HREN-Identity.exe','HRENID.EXE|HREN-Identity.exe','HrenInstallFolder')
}
$sources = @{}
foreach ($key in $files.Keys) {
    $sources[$key] = if ($key -eq 'FIdentity') { $IdentityExecutable } else { Join-Path $ApplicationDirectory $files[$key][0] }
    if ($sources[$key] -and !(Test-Path -LiteralPath $sources[$key] -PathType Leaf)) { throw 'Expected input payload is missing.' }
}
$expectedApp = @($files.Keys | Where-Object { $_ -ne 'FIdentity' } | ForEach-Object { $files[$_][0] })
$entries = @(Get-ChildItem -LiteralPath $ApplicationDirectory -Recurse -Force)
if (@($entries | Where-Object { !$_.PSIsContainer }).Count -ne 9) { throw 'Unexpected application payload count.' }
foreach ($entry in $entries) {
    $relative = [IO.Path]::GetRelativePath($ApplicationDirectory,$entry.FullName).Replace('\','/')
    if (($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        ($entry.PSIsContainer -and $relative -cne 'LICENSES') -or
        (!$entry.PSIsContainer -and $relative -cnotin $expectedApp)) { throw 'Unexpected application payload entry.' }
}

function Expected-Guid {
    param([string]$Name)
    $bytes = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("HREN Studio MSI 2026|$Name"))
    $bytes[6] = ($bytes[6] -band 15) -bor 80
    $bytes[8] = ($bytes[8] -band 63) -bor 128
    $hex = [Convert]::ToHexString($bytes[0..15])
    return "{$($hex.Substring(0,8))-$($hex.Substring(8,4))-$($hex.Substring(12,4))-$($hex.Substring(16,4))-$($hex.Substring(20,12))}"
}

function Read-Rows {
    param([string]$Query)
    $view = $database.OpenView($Query)
    try {
        $null = $view.Execute()
        while ($record = $view.Fetch()) {
            try {
                $row = @(for ($i=1; $i -le $record.FieldCount(); $i++) { $record.StringData($i) })
                Write-Output -NoEnumerate $row
            } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record) }
        }
    } finally { $null = $view.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view) }
}

function Assert-Rows {
    param([string]$Table,[object[]]$Expected)
    $query = if ($Table -eq '_Tables') { 'SELECT `Name` FROM `_Tables`' } else { 'SELECT * FROM `' + $Table + '`' }
    $actual = @(Read-Rows $query)
    $a = @($actual | ForEach-Object { $_ -join [char]31 } | Sort-Object -CaseSensitive)
    $b = @($Expected | ForEach-Object { $_ -join [char]31 } | Sort-Object -CaseSensitive)
    if ($a.Count -ne $b.Count -or ($a.Count -gt 0 -and (Compare-Object -ReferenceObject $b -DifferenceObject $a -CaseSensitive))) {
        throw "Unexpected MSI rows in $Table ($($a.Count) rows, expected $($b.Count))."
    }
}

function Read-StreamFile {
    param([string]$Query,[string]$Destination,[long]$Maximum)
    $view = $database.OpenView($Query)
    $record = $null
    $output = $null
    try {
        $view.Execute()
        $record = $view.Fetch()
        if (!$record) { throw 'Expected MSI stream is absent.' }
        $size = [long]$record.DataSize(1)
        if ($size -le 0 -or $size -gt $Maximum) { throw 'Unexpected MSI stream size.' }
        $output = [IO.File]::Open($Destination,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        while ($output.Length -lt $size) {
            $chunk = $record.ReadStream(1,[int][Math]::Min(65536,$size-$output.Length),1)
            if (!$chunk.Length) { throw 'Incomplete MSI stream.' }
            $bytes = [byte[]][char[]]$chunk
            $output.Write($bytes,0,$bytes.Length)
        }
        if ($output.Length -ne $size -or $view.Fetch()) { throw 'Unexpected MSI stream record.' }
    } finally {
        if ($output) { $output.Dispose() }
        if ($record) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($record) }
        $view.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
    }
}

function Test-Cabinet {
    param([string]$Cabinet,[Hashtable]$Sizes)
    # Inspect the cabinet file table before allowing the system extractor to write any files.
    $bytes = [IO.File]::ReadAllBytes($Cabinet)
    if ($bytes.Length -lt 36 -or [Text.Encoding]::ASCII.GetString($bytes,0,4) -cne 'MSCF' -or
        [BitConverter]::ToUInt32($bytes,8) -ne $bytes.Length -or
        [BitConverter]::ToUInt16($bytes,30) -ne 0 -or [BitConverter]::ToUInt16($bytes,34) -ne 0) {
        throw 'Invalid or multi-part cabinet.'
    }
    $offset = [long][BitConverter]::ToUInt32($bytes,16)
    $folders = [BitConverter]::ToUInt16($bytes,26)
    $count = [BitConverter]::ToUInt16($bytes,28)
    if ($folders -lt 1 -or $count -ne $Sizes.Count -or $offset -lt 36 -or $offset -gt ($bytes.Length-17)) { throw 'Unexpected cabinet file table.' }
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    for ($i=0; $i -lt $count; $i++) {
        if ($offset -gt ($bytes.Length-17)) { throw 'Truncated cabinet file table.' }
        $length = [BitConverter]::ToUInt32($bytes,[int]$offset)
        $folder = [BitConverter]::ToUInt16($bytes,[int]($offset+8))
        $offset += 16
        $end = [Array]::IndexOf($bytes,[byte]0,[int]$offset)
        if ($end -le $offset -or $end-$offset -gt 72) { throw 'Invalid cabinet file name.' }
        $name = [Text.Encoding]::ASCII.GetString($bytes,[int]$offset,[int]($end-$offset))
        if ($name -cnotin @($Sizes.Keys) -or !$seen.Add($name) -or
            $folder -ge $folders -or $length -ne $Sizes[$name]) { throw 'Unexpected cabinet payload entry.' }
        $offset = $end+1
    }
}

function Test-IdentityImage {
    param([string]$Image)
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($Image)
    if ($info.ProductName -cne 'HREN Studio' -or $info.FileDescription -cne 'HREN Identity' -or
        $info.InternalName -cne 'HREN-Identity.exe' -or $info.OriginalFilename -cne 'HREN-Identity.exe' -or
        $info.FileVersion -cne "$Version.0" -or $info.ProductVersion -cne $Version -or
        $info.LegalCopyright -cne 'Copyright (c) 2026 me@olegfed.ru' -or
        $info.Comments -cne 'Local account installation identity | GPLv3 + Commercial License') {
        throw 'Identity executable version metadata mismatch.'
    }
    $bytes = [IO.File]::ReadAllBytes($Image)
    if ($bytes.Length -lt 64 -or [BitConverter]::ToUInt16($bytes,0) -ne 0x5a4d) { throw 'Invalid identity executable.' }
    $pe = [BitConverter]::ToInt32($bytes,60)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length-26) -or [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes,$pe+24) -ne 0x20b) {
        throw 'Identity executable must be a Windows x64 PE image.'
    }
    $segment = '[\p{L}\p{N}_.()@+~ -]'
    $pattern = "(?i)(?<![\p{L}\p{N}_])(?:[a-z]:[\\/](?:$segment{1,100}[\\/])+$segment{1,100}|[a-z]:[\\/]$segment{1,100}\.[a-z0-9]{1,10}|\\\\$segment{2,100}\\$segment{2,100}\\$segment{1,100}|/(?:Users|home|var/tmp|tmp|root)/$segment{2,100}|[\w.-]+\.pdb\b)"
    foreach ($text in @([Text.Encoding]::UTF8.GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes),
            [Text.Encoding]::Unicode.GetString($bytes,1,$bytes.Length-1))) {
        if ([regex]::IsMatch($text,$pattern)) { throw 'Identity executable contains a local path or PDB reference.' }
    }
    if ($SigningThumbprint) {
        $signature = Get-AuthenticodeSignature -LiteralPath $Image
        if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate -or
            $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint) { throw 'Identity executable signature is missing or invalid.' }
    }
}

$temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
$stage = Join-Path $temporaryRoot ('hren-msi-check-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
$installer = $null
$database = $null
try {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = $installer.OpenDatabase($Path,0)
    Assert-Rows '_Tables' @(
        @('Property'),@('Directory'),@('Component'),@('Feature'),@('FeatureComponents'),@('File'),@('MsiFileHash'),
        @('Media'),@('Registry'),@('Shortcut'),@('Binary'),@('CustomAction'),@('LaunchCondition'),@('Upgrade'),
        @('InstallExecuteSequence'),@('InstallUISequence'),@('TextStyle'),@('Dialog'),@('Control'),@('ControlEvent'))
    $streams = @(Read-Rows 'SELECT `Name` FROM `_Streams`' | ForEach-Object { $_[0] })
    if ($SigningThumbprint) {
        # Authenticode may add these OLE signature streams to the database. The
        # calling release verifier validates the MSI's own signature separately.
        $streams = @($streams | Where-Object { $_ -cnotin @(([char]5+'DigitalSignature'),([char]5+'MsiDigitalSignatureEx')) })
    }
    if ((($streams | Sort-Object) -join '|') -cne ((@('payload.cab','Binary.IdentityBinary',([char]5+'SummaryInformation')) | Sort-Object) -join '|')) {
        throw 'Unexpected MSI streams.'
    }
    $summary = $database.SummaryInformation(0)
    try {
        if ($summary.Property(1) -ne 1252 -or $summary.Property(2) -cne 'Installation Database' -or
            $summary.Property(3) -cne 'HREN Studio' -or $summary.Property(4) -cne 'me@olegfed.ru' -or
            $summary.Property(18) -cne 'HREN Studio' -or
            $summary.Property(7) -cne 'x64;1033' -or $summary.Property(14) -ne 500 -or
            $summary.Property(15) -ne 10 -or $summary.Property(9) -notmatch '^\{[0-9A-Fa-f-]{36}\}$') {
            throw 'Unexpected Windows Installer author, package, platform or privilege metadata.'
        }
        foreach ($index in @(5,6,8,16,17)) {
            if ($summary.Property($index)) { throw "Unexpected Windows Installer metadata field $index." }
        }
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($summary) }
    $upgrade = Expected-Guid 'Upgrade'
    Assert-Rows Property @(
        @('ProductCode',(Expected-Guid "Product $Version")), @('UpgradeCode',$upgrade), @('ProductName','HREN Studio'),
        @('ProductVersion',$Version), @('ProductLanguage','1033'), @('Manufacturer','me@olegfed.ru'),
        @('MSIINSTALLPERUSER','1'), @('INSTALLLEVEL','1'), @('ARPNOMODIFY','1'),
        @('ARPCOMMENTS','HREN Studio for this Windows user'), @('DefaultUIFont','HrenFont'),
        @('SecureCustomProperties','OLDPRODUCTS;NEWERPRODUCTS'))
    Assert-Rows Directory @(
        @('TARGETDIR',$null,'SourceDir'), @('LocalAppDataFolder','TARGETDIR','.'),
        @('HrenProgramsFolder','LocalAppDataFolder','Programs'),
        @('HrenInstallFolder','HrenProgramsFolder','HRENSTU~1|HREN Studio'),
        @('HrenLicensesFolder','HrenInstallFolder','LICENSES'), @('ProgramMenuFolder','TARGETDIR','.'))
    Assert-Rows Feature @(,@('Main',$null,'HREN Studio','Local application and personal Windows identity',1,1,'HrenInstallFolder',0))
    $binaryNames = @(Read-Rows 'SELECT `Name` FROM `Binary`' | ForEach-Object { $_[0] })
    if ($binaryNames.Count -ne 1 -or $binaryNames[0] -cne 'IdentityBinary') { throw 'Unexpected custom action binary.' }
    $binary = Join-Path $stage 'identity.exe'
    $identityMaximum = if ($IdentityExecutable) { (Get-Item -LiteralPath $IdentityExecutable).Length } else { 64MB }
    Read-StreamFile 'SELECT `Data` FROM `Binary` WHERE `Name` = ''IdentityBinary''' $binary $identityMaximum
    if ($IdentityExecutable) {
        if ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $IdentityExecutable -Algorithm SHA256).Hash) {
            throw 'Embedded identity custom action differs from the expected executable.'
        }
    } else {
        $sources['FIdentity'] = $binary
    }
    $componentRows = @()
    $featureRows = @()
    $registryRows = @()
    $fileRows = @()
    $hashRows = @()
    $sizes = @{}
    $sequence = 0
    foreach ($key in $files.Keys) {
        $sequence++
        $componentRows += ,@("C$key",(Expected-Guid "Component $key"),$files[$key][2],260,$null,"R$key")
        $featureRows += ,@('Main',"C$key")
        $registryRows += ,@("R$key",1,'Software\HREN Studio\Installer\Components',$key,'1',"C$key")
        $size = (Get-Item -LiteralPath $sources[$key]).Length
        $sizes[$key] = $size
        $fileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($sources[$key])
        $numericVersion = if ($fileVersion.FileVersion) {
            "$($fileVersion.FileMajorPart).$($fileVersion.FileMinorPart).$($fileVersion.FileBuildPart).$($fileVersion.FilePrivatePart)"
        } else { $null }
        $fileRows += ,@($key,"C$key",$files[$key][1],$size,$numericVersion,$null,16896,$sequence)
        if (!$numericVersion) {
            $h = $installer.FileHash($sources[$key],0)
            try { $hashRows += ,@($key,0,$h.IntegerData(1),$h.IntegerData(2),$h.IntegerData(3),$h.IntegerData(4)) }
            finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($h) }
        }
    }
    $componentRows += ,@('CShortcut',(Expected-Guid 'Component Shortcut'),'ProgramMenuFolder',260,$null,'RShortcut')
    $featureRows += ,@('Main','CShortcut')
    $registryRows += ,@('RShortcut',1,'Software\HREN Studio\Installer\Components','Shortcut','1','CShortcut')
    Assert-Rows Component $componentRows
    Assert-Rows FeatureComponents $featureRows
    Assert-Rows Registry $registryRows
    Assert-Rows File $fileRows
    Assert-Rows MsiFileHash $hashRows
    Assert-Rows Shortcut @(,@('HrenShortcut','ProgramMenuFolder','HRENSTU~1|HREN Studio','CShortcut','[#FApp]',$null,'HREN Studio',$null,$null,$null,1,'HrenInstallFolder',$null,$null,$null,$null))
    Assert-Rows Media @(,@(1,10,$null,'#payload.cab',$null,$null))
    Assert-Rows LaunchCondition @(@('NOT ALLUSERS','This package installs only for the current Windows user.'),
        @('VersionNT64','HREN Studio requires 64-bit Windows.'), @('NOT NEWERPRODUCTS','A newer HREN Studio version is already installed.'))
    Assert-Rows Upgrade @(@($upgrade,$null,$Version,$null,0,$null,'OLDPRODUCTS'),
        @($upgrade,$Version,$null,$null,2,$null,'NEWERPRODUCTS'))

    $actions = @(Read-Rows 'SELECT * FROM `CustomAction`')
    $setter = @($actions | Where-Object { $_[0] -ceq 'HrenSetTransaction' })
    if ($setter.Count -ne 1 -or $setter[0][3] -cnotmatch '^[a-f0-9]{32}\|\[CLIENTPROCESSID\]\|\[Date\]\|\[Time\]$') {
        throw 'Invalid installer transaction token.'
    }
    Assert-Rows CustomAction @(
        @('HrenSetTransaction',51,'HrenTransaction',$setter[0][3],$null),
        @('HrenRollbackInstall',1282,'IdentityBinary','--rollback-install "[HrenTransaction]"',$null),
        @('HrenInstall',1026,'IdentityBinary','--install "[HrenTransaction]"',$null),
        @('HrenCommitInstall',1538,'IdentityBinary','--commit-install "[HrenTransaction]"',$null),
        @('HrenCommitRemove',1538,'IdentityBinary','--remove',$null))
    $installCondition = 'NOT (REMOVE~="ALL")'
    Assert-Rows InstallExecuteSequence @(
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
        @('PublishProduct',$null,6400), @('InstallFinalize',$null,6600))
    Assert-Rows InstallUISequence @(
        @('FindRelatedProducts',$null,25), @('LaunchConditions',$null,100), @('CostInitialize',$null,800),
        @('FileCost',$null,900), @('CostFinalize',$null,1000), @('HrenWelcome','NOT Installed',1100), @('ExecuteAction',$null,1300))
    Assert-Rows TextStyle @(,@('HrenFont','Segoe UI',9,0,0))
    Assert-Rows Dialog @(,@('HrenWelcome',50,50,370,160,3,'HREN Studio','Install','Install','Cancel'))
    Assert-Rows Control @(
        @('HrenWelcome','Notice','Text',20,17,330,96,3,$null,
            'HREN Studio installs for your Windows account. Setup creates a personal certificate and private key on this account for local identity. The Windows trust store is not modified. Removing the application removes its own identity, and preserves your projects.',$null,$null),
        @('HrenWelcome','Install','PushButton',211,130,65,18,3,$null,'Install','Cancel',$null),
        @('HrenWelcome','Cancel','PushButton',284,130,65,18,3,$null,'Cancel','Install',$null))
    Assert-Rows ControlEvent @(@('HrenWelcome','Install','EndDialog','Return','1',1),@('HrenWelcome','Cancel','EndDialog','Exit','1',1))
    if (!$IdentityExecutable -or $SigningThumbprint) { Test-IdentityImage $binary }
    $cabinet = Join-Path $stage 'payload.cab'
    $maximum = [long]($sizes.Values | Measure-Object -Sum).Sum + 1048576
    Read-StreamFile 'SELECT `Data` FROM `_Streams` WHERE `Name` = ''payload.cab''' $cabinet $maximum
    Test-Cabinet $cabinet $sizes
    $expanded = Join-Path $stage 'expanded'
    New-Item -ItemType Directory -Path $expanded | Out-Null
    & "$env:SystemRoot/System32/expand.exe" '-F:*' $cabinet $expanded | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cabinet extraction failed.' }
    $actual = @(Get-ChildItem -LiteralPath $expanded -Force)
    if ($actual.Count -ne $files.Count -or ($actual | Where-Object { $_.PSIsContainer -or $_.Name -cnotin @($files.Keys) -or $_.LinkType })) {
        throw 'Unexpected extracted cabinet files.'
    }
    foreach ($key in $files.Keys) {
        if ((Get-FileHash -LiteralPath "$expanded/$key" -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $sources[$key] -Algorithm SHA256).Hash) {
            throw "MSI payload digest mismatch: $key"
        }
    }
    Write-Output "Verified HREN Studio $Version MSI tables, user-only installation, identity actions and ten payload hashes."
} finally {
    if ($database) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($database) }
    if ($installer) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer) }
    if ([IO.Path]::GetFullPath($stage).StartsWith($temporaryRoot + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -and
        (Split-Path -Leaf $stage) -match '^hren-msi-check-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
