param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $Package).Path)
try {
    $reader = [IO.StreamReader]::new($zip.GetEntry('AppxManifest.xml').Open())
    try { [xml]$doc = $reader.ReadToEnd() } finally { $reader.Dispose() }
    $p = $doc.Package
    if ($p.Identity.Name -ne 'BornCode.BornCompress' -or
        $p.Identity.Publisher -ne 'CN=369F316D-294F-4334-91DE-2A537C3D1DC1' -or
        $p.Properties.PublisherDisplayName -ne 'BornCode') { throw 'Wrong Store identity' }
    $app = $p.Applications.Application
    if ($app.Executable -ne 'BornCompress.exe' -or $app.VisualElements.AppListEntry -eq 'none' -or
        $p.Properties.AllowExternalContent) { throw 'Expected a full desktop app' }
    if ($doc.OuterXml -match 'D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21|ItemType Type="\*"') { throw 'Invalid Store menu' }
    foreach ($name in 'BornCompress.exe','ffmpeg.exe','CompressVideoExtension.dll','resources.pri') {
        if (!$zip.GetEntry($name).Length) { throw "Missing $name" }
    }
    if ($zip.Entries.FullName -match '\.(pfx|cer|msi|ps1)$') { throw 'Unexpected installer files' }
    "Verified $($p.Identity.Name) $($p.Identity.Version)"
} finally { $zip.Dispose() }
