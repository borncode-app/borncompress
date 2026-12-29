param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
    $PSNativeCommandUseErrorActionPreference = $false
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-ZipText {
    param($Archive, [string]$Name)
    $entry = $Archive.GetEntry($Name)
    if ($null -eq $entry -or $entry.Length -le 0) { throw "Missing $Name" }
    $reader = [IO.StreamReader]::new($entry.Open())
    try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
}

function Get-ZipEntrySha256 {
    param($Archive, [string]$Name)
    $entry = $Archive.GetEntry($Name)
    if ($null -eq $entry -or $entry.Length -le 0) { throw "Missing $Name" }
    $stream = $entry.Open()
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
        $stream.Dispose()
    }
}

function Get-ZipEntryBytes {
    param($Archive, [string]$Name)
    $entry = $Archive.GetEntry($Name)
    if ($null -eq $entry -or $entry.Length -le 0) { throw "Missing $Name" }
    $stream = $entry.Open()
    $memory = [IO.MemoryStream]::new()
    try {
        $stream.CopyTo($memory)
        return $memory.ToArray()
    } finally {
        $memory.Dispose()
        $stream.Dispose()
    }
}

$repoRoot = Split-Path $PSScriptRoot -Parent
$cargo = Get-Content (Join-Path $repoRoot 'native\Cargo.toml') -Raw
$versionMatch = [regex]::Match($cargo, '(?ms)\[workspace\.package\].*?version\s*=\s*"([^"]+)"')
if (-not $versionMatch.Success) { throw 'Missing Cargo workspace version' }
$version = $versionMatch.Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Workspace version must look like X.Y.Z: $version" }
$expectedVersion = "$version.0"
$licenseFiles = @('FFMPEG-COPYING.GPLv2.txt', 'THIRD-PARTY-NOTICES.txt')
$licenseDir = Join-Path $PSScriptRoot 'licenses'
$forbiddenStoreStrings = @(
    'latest.json',
    'api.github.com/repos/',
    'msiexec',
    'BornCompress-update',
    'BornCompressUpdate',
    'BornCompress-Setup.msi',
    '--update-failed',
    'BORNCOMPRESS_STORE_UPDATE_SIMULATE',
    'BORNCODE_STORE_UPDATE_SIMULATE'
)
$tempDir = Join-Path ([IO.Path]::GetTempPath()) ("borncompress-store-test-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null
try {
    $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Package).Path)
    try {
        [xml]$doc = Get-ZipText -Archive $zip -Name 'AppxManifest.xml'
        $p = $doc.Package
        $identityName = $p.Identity.Name
        $identityVersion = $p.Identity.Version
        if ($identityName -ne 'BornCode.BornCompress' -or
            $p.Identity.Publisher -ne 'CN=369F316D-294F-4334-91DE-2A537C3D1DC1' -or
            $p.Properties.PublisherDisplayName -ne 'BornCode') { throw 'Wrong Store identity' }
        if ($identityVersion -ne $expectedVersion) {
            throw "Wrong Store package version: expected $expectedVersion, got $identityVersion"
        }
        $app = $p.Applications.Application
        if ($p.Properties.DisplayName -ne 'Born Compress' -or
            $app.VisualElements.DisplayName -ne 'Born Compress') {
            throw 'Wrong Store display name: expected Born Compress'
        }
        if ($app.Executable -ne 'BornCompress.exe' -or $app.VisualElements.AppListEntry -eq 'none') {
            throw 'Expected a full desktop app'
        }
        if ($doc.OuterXml -match 'unvirtualizedResources|AllowExternalContent') {
            throw 'Store package must not declare unvirtualizedResources or AllowExternalContent'
        }
        $capabilityNodes = @($doc.SelectNodes("//*[local-name()='Capabilities']/*"))
        $expectedCapabilityNamespace = 'http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities'
        if ($capabilityNodes.Count -ne 1 -or
            $capabilityNodes[0].LocalName -ne 'Capability' -or
            $capabilityNodes[0].NamespaceURI -ne $expectedCapabilityNamespace -or
            $capabilityNodes[0].GetAttribute('Name') -ne 'runFullTrust') {
            $names = @($capabilityNodes | ForEach-Object { "$($_.LocalName):$($_.GetAttribute('Name'))" })
            throw "Unexpected Store capabilities (expected only rescap:Capability runFullTrust): $($names -join ', ')"
        }
        if ($doc.OuterXml -match 'D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21|ItemType Type="\*"') { throw 'Invalid Store menu' }
        if ($doc.OuterXml -notmatch '50CDFC35-0245-41B7-9346-AD24B7C6688D') { throw 'Missing Store COM class' }
        foreach ($name in 'BornCompress.exe', 'ffmpeg.exe', 'CompressVideoExtension.dll', 'resources.pri', 'LICENSE.txt', 'FFmpeg-notice.txt') {
            if (-not $zip.GetEntry($name) -or !$zip.GetEntry($name).Length) { throw "Missing $name" }
        }
        if ($zip.Entries.FullName -match '\.(pfx|cer|msi|ps1)$') { throw 'Unexpected installer files' }
        if ($zip.Entries.FullName -match '(^|/)GPL-3\.0\.txt$') { throw 'Unexpected GPL-3.0.txt; the Store package ships the lean GPL v2+ notices' }

        $exeBytes = Get-ZipEntryBytes -Archive $zip -Name 'BornCompress.exe'
        $latin1 = [Text.Encoding]::GetEncoding(28591)
        $exeText = $latin1.GetString($exeBytes)
        foreach ($forbidden in $forbiddenStoreStrings) {
            $asciiIndex = $exeText.IndexOf($forbidden, [StringComparison]::Ordinal)
            $utf16Bytes = [Text.Encoding]::Unicode.GetBytes($forbidden)
            $utf16Text = $latin1.GetString($utf16Bytes)
            $utf16Index = $exeText.IndexOf($utf16Text, [StringComparison]::Ordinal)
            if ($asciiIndex -ge 0 -or $utf16Index -ge 0) {
                $encoding = if ($asciiIndex -ge 0) { 'UTF-8/ASCII' } else { 'UTF-16' }
                throw "Store package BornCompress.exe contains forbidden updater or simulation string '$forbidden' ($encoding)"
            }
        }

        foreach ($name in $licenseFiles) {
            $repoNotice = Join-Path $licenseDir $name
            if (-not (Test-Path -LiteralPath $repoNotice -PathType Leaf)) { throw "Missing repository notice: $repoNotice" }
            $entryHash = Get-ZipEntrySha256 -Archive $zip -Name $name
            $repoHash = (Get-FileHash -LiteralPath $repoNotice -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($entryHash -ne $repoHash) { throw "$name in the package differs from installer\licenses\$name" }
        }

        $ffmpegNotice = Get-ZipText -Archive $zip -Name 'FFmpeg-notice.txt'
        if ($ffmpegNotice -match 'gyan\.dev') { throw 'FFmpeg-notice.txt still points at gyan.dev' }
        $releaseTag = "v$version"
        $releaseUrl = "https://github.com/borncode-app/borncompress/releases/tag/$releaseTag"
        $sourceUrl = "https://github.com/borncode-app/borncompress/releases/download/$releaseTag/BornCompress-FFmpeg-source.zip"
        foreach ($expected in @($releaseUrl, $sourceUrl, 'FFMPEG-COPYING.GPLv2.txt', 'THIRD-PARTY-NOTICES.txt')) {
            if ($ffmpegNotice -notmatch [regex]::Escape($expected)) {
                throw "FFmpeg-notice.txt does not name the $releaseTag release and its corresponding source: missing $expected"
            }
        }

        $ffmpegEntry = $zip.GetEntry('ffmpeg.exe')
        $ffmpegPath = Join-Path $tempDir 'ffmpeg.exe'
        [IO.Compression.ZipFileExtensions]::ExtractToFile($ffmpegEntry, $ffmpegPath, $true)
    } finally {
        $zip.Dispose()
    }

    $licenseLines = & $ffmpegPath -L 2>&1
    $licenseExit = $LASTEXITCODE
    $license = ($licenseLines | Out-String)
    if ($licenseExit -ne 0) { throw "Packaged ffmpeg -L failed with exit code $licenseExit" }
    $expectedLicense = '(?s)GNU General Public License.*?either version 2 of the License, or\s+\(at your option\) any later version'
    if ($license -notmatch $expectedLicense -or $license -match 'either version 3 of the License') {
        throw 'Packaged ffmpeg.exe is not GPL version 2 or later'
    }
    $versionLines = & $ffmpegPath -hide_banner -version 2>&1
    $versionExit = $LASTEXITCODE
    $versionText = ($versionLines | Out-String)
    if ($versionExit -ne 0) { throw "Packaged ffmpeg -version failed with exit code $versionExit" }
    if ($versionText -notmatch '(?m)^ffmpeg version 9\.1 Copyright ') { throw 'Packaged ffmpeg.exe is not FFmpeg 9.1' }
    $config = ($versionText -split "`r?`n" | Where-Object { $_ -match '^\s*configuration: ' } | Select-Object -First 1)
    if (-not $config) { throw 'Packaged ffmpeg.exe -version did not print a configuration line' }
    foreach ($flag in @('--enable-gpl', '--enable-libx264', '--enable-libdav1d', '--enable-zlib', '--enable-ffnvcodec', '--enable-nvenc')) {
        if ($config -notmatch ('(^|\s)' + [regex]::Escape($flag) + '(\s|$)')) {
            throw "Packaged ffmpeg.exe configuration is missing $flag required by the bundled notices"
        }
    }
    if ($config -match '(^|\s)--enable-version3(\s|$)') { throw 'Packaged ffmpeg.exe enables GPL version 3' }
    if ($config -match '(^|\s)--enable-nonfree(\s|$)') { throw 'Packaged ffmpeg.exe enables nonfree components' }

    "Verified $identityName $identityVersion"
} finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
