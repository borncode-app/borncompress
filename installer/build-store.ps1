# Unsigned full package for Partner Center. The MSI and its sparse MSIX are independent.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$shell = Join-Path $root 'shell_extension'
$licenses = Join-Path $PSScriptRoot 'licenses'
$output = Join-Path $PSScriptRoot 'out'
$stage = Join-Path $root 'native\target\store\stage'
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$sdk) { throw 'Windows SDK MakeAppx required' }
$version = (Select-String -Path "$root\native\Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches.Groups[1].Value
if (!$version) { throw 'Missing Cargo workspace version' }
& "$root\native\package.ps1" -Store
New-Item -ItemType Directory -Force $output | Out-Null
$cpp = Join-Path $root 'native\target\store\shell'
New-Item -ItemType Directory -Force $cpp | Out-Null
Copy-Item "$shell\CompressVideoExtension.cpp","$shell\exports.def","$shell\build_cpp.bat" $cpp
$oldCL = $env:CL
Push-Location $cpp
try {
    $env:CL = "$oldCL /DBORNCOMPRESS_STORE"
    & .\build_cpp.bat
    if ($LASTEXITCODE) { throw 'Store extension build failed' }
    Copy-Item .\CompressVideoExtension.dll $stage
} finally {
    $env:CL = $oldCL
    Pop-Location
}
Copy-Item "$shell\Assets\*.png" "$stage\assets"
Copy-Item "$root\LICENSE" "$stage\LICENSE.txt"
foreach ($name in @('FFMPEG-COPYING.GPLv2.txt', 'THIRD-PARTY-NOTICES.txt')) {
    $notice = Join-Path $licenses $name
    if (-not (Test-Path -LiteralPath $notice -PathType Leaf)) { throw "Missing FFmpeg notice: $notice" }
    Copy-Item -LiteralPath $notice -Destination (Join-Path $stage $name) -Force
}
$info = & "$stage\ffmpeg.exe" -version
if ($LASTEXITCODE) { throw 'FFmpeg -version failed' }
$releaseTag = "v$version"
$releaseUrl = "https://github.com/borncode-app/borncompress/releases/tag/$releaseTag"
$sourceUrl = "https://github.com/borncode-app/borncompress/releases/download/$releaseTag/BornCompress-FFmpeg-source.zip"
@('FFmpeg is a separate executable distributed under the GNU General Public License, version 2 or later.',
  'Bundled license: FFMPEG-COPYING.GPLv2.txt',
  'Bundled third-party notices: THIRD-PARTY-NOTICES.txt',
  "Release: $releaseUrl",
  "Corresponding source: $sourceUrl") + $info |
    Set-Content "$stage\FFmpeg-notice.txt" -Encoding utf8

# Keep video types in sync with the MSI extension, with a distinct packaged COM class.
[xml]$xml = (Get-Content "$shell\AppxManifest.xml" -Raw).Replace(
    'D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21', '50CDFC35-0245-41B7-9346-AD24B7C6688D')
$p = $xml.Package
$p.Identity.Name = 'BornCode.BornCompress'
$p.Identity.Publisher = 'CN=369F316D-294F-4334-91DE-2A537C3D1DC1'
$p.Identity.Version = "$version.0"
$p.Properties.DisplayName = 'Born Compress'
$p.Properties.PublisherDisplayName = 'BornCode'
foreach ($node in $xml.SelectNodes("//*[local-name()='AllowExternalContent' or @Name='unvirtualizedResources'] | //comment()")) {
    [void]$node.ParentNode.RemoveChild($node)
}
$app = $p.Applications.Application
$app.Executable = 'BornCompress.exe'
$app.RemoveAttribute('uap10:RuntimeBehavior')
$app.RemoveAttribute('uap10:TrustLevel')
$app.SetAttribute('EntryPoint','Windows.FullTrustApplication')
$app.VisualElements.SetAttribute('DisplayName','Born Compress')
$app.VisualElements.RemoveAttribute('AppListEntry')
$xml.Save("$stage\AppxManifest.xml")
$package = "$output\BornCompress-$version-x64.msix"
& $sdk.FullName pack /o /d $stage /p $package
if ($LASTEXITCODE) { throw 'MSIX packaging failed' }
& "$PSScriptRoot\test-store.ps1" $package
