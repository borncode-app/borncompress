param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Notes,
    [Parameter(Mandatory = $true)][string[]]$Assets
)

# Publish a GitHub Release without ever exposing an incomplete asset list.
# Uses the gh CLI manual (checked with gh 2.103.2): release create can draft,
# upload and publish in one command without a separate verification step, so
# this creates an explicit draft, uploads assets, verifies the draft asset list,
# and only then publishes with release edit --draft=false. A failed upload
# leaves a draft that a rerun resumes; a published release is never modified.

$ErrorActionPreference = "Stop"
if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
    $PSNativeCommandUseErrorActionPreference = $false
}

if ([string]::IsNullOrWhiteSpace($Tag)) { throw "Tag is required" }
if ([string]::IsNullOrWhiteSpace($Version)) { throw "Version is required" }
if ([string]::IsNullOrWhiteSpace($Notes)) { throw "Notes are required" }
if (-not $Assets -or $Assets.Count -eq 0) { throw "At least one release asset is required" }

$resolvedAssets = New-Object 'System.Collections.Generic.List[string]'
$expectedNames = New-Object 'System.Collections.Generic.List[string]'
foreach ($asset in $Assets) {
    if ([string]::IsNullOrWhiteSpace($asset)) { throw "Release asset path must not be empty" }
    $resolved = (Resolve-Path -LiteralPath $asset -ErrorAction Stop).Path
    if (-not (Test-Path -LiteralPath $resolved -PathType Leaf)) {
        throw "Release asset is not a file: $asset"
    }
    $name = [System.IO.Path]::GetFileName($resolved)
    if ($expectedNames -contains $name) { throw "Duplicate release asset name: $name" }
    $resolvedAssets.Add($resolved)
    $expectedNames.Add($name)
}

function Invoke-Gh {
    param([Parameter(Mandatory = $true)][string[]]$Arguments)

    $stderrFile = [System.IO.Path]::GetTempFileName()
    try {
        $outputLines = & gh @Arguments 2> $stderrFile
        $exitCode = $LASTEXITCODE
        $stderrText = ""
        if (Test-Path -LiteralPath $stderrFile) {
            $stderrText = Get-Content -LiteralPath $stderrFile -Raw
            if ($null -eq $stderrText) { $stderrText = "" }
        }
    } finally {
        Remove-Item -LiteralPath $stderrFile -Force -ErrorAction SilentlyContinue
    }
    $stdoutText = ""
    if ($null -ne $outputLines) {
        $stdoutText = (@($outputLines) | ForEach-Object { [string]$_ }) -join "`n"
    }
    if ($exitCode -ne 0) {
        $detail = $stderrText.Trim()
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = $stdoutText.Trim() }
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = "(no output)" }
        throw "gh $($Arguments -join ' ') failed with exit code ${exitCode}: $detail"
    }
    return [pscustomobject]@{
        ExitCode = $exitCode
        Output   = $stdoutText
        Error    = $stderrText
    }
}

function Assert-ReleaseAssets {
    param(
        [Parameter(Mandatory = $true)]$Release,
        [Parameter(Mandatory = $true)][bool]$ExpectedDraft
    )

    if ($null -eq $Release -or $null -eq $Release.PSObject.Properties['isDraft']) {
        throw "gh release view output has no isDraft field for $Tag"
    }
    if ([bool]$Release.isDraft -ne $ExpectedDraft) {
        $actual = if ($Release.isDraft) { "draft" } else { "published" }
        $wanted = if ($ExpectedDraft) { "draft" } else { "published" }
        throw "Release $Tag is $actual but expected $wanted"
    }

    $actualAssets = @{}
    foreach ($asset in @($Release.assets)) {
        if ($null -eq $asset) { continue }
        if ($null -eq $asset.PSObject.Properties['name']) {
            throw "gh release view returned an asset without a name for $Tag"
        }
        $name = [string]$asset.name
        if ($actualAssets.ContainsKey($name)) { throw "Release $Tag lists duplicate asset: $name" }
        if ($null -ne $asset.PSObject.Properties['size'] -and [int64]$asset.size -le 0) {
            throw "Release $Tag has an empty asset: $name"
        }
        $actualAssets[$name] = $asset
    }

    foreach ($name in $expectedNames) {
        if (-not $actualAssets.ContainsKey($name)) {
            throw "Release $Tag is missing required asset: $name"
        }
    }
    $extra = @($actualAssets.Keys | Where-Object { $expectedNames -notcontains $_ } | Sort-Object)
    if ($extra.Count -gt 0) {
        throw "Release $Tag has unexpected assets: $($extra -join ', ')"
    }
}

function Get-ReleasePayload {
    param([Parameter(Mandatory = $true)][string]$Json)
    if ([string]::IsNullOrWhiteSpace($Json)) { return $null }
    return ($Json | ConvertFrom-Json)
}

# Look up the tag. gh release list includes draft releases for tokens with push access.
$listResult = Invoke-Gh @("release", "list", "--json", "tagName,isDraft", "--limit", "1000")
$releases = @()
if (-not [string]::IsNullOrWhiteSpace($listResult.Output)) {
    $parsed = $listResult.Output | ConvertFrom-Json
    if ($null -ne $parsed) { $releases = @($parsed) }
}
$matching = @($releases | Where-Object { $_.tagName -eq $Tag })
if ($matching.Count -gt 1) {
    throw "Multiple releases found for tag $Tag; refusing to publish"
}
if ($matching.Count -eq 1) {
    if ($null -eq $matching[0].PSObject.Properties['isDraft']) {
        throw "gh release list returned no isDraft field for $Tag"
    }
    if (-not [bool]$matching[0].isDraft) {
        throw "Release $Tag is already published; refusing to modify a published release"
    }
    Write-Host "Resuming unpublished draft release $Tag"
} else {
    Write-Host "Creating draft release $Tag"
    $createArgs = @(
        "release", "create", $Tag,
        "--draft",
        "--verify-tag",
        "--title", "BornCompress $Version",
        "--generate-notes",
        "--notes", $Notes
    )
    Invoke-Gh -Arguments $createArgs | Out-Null
}

# Upload/replace every expected asset on the draft.
Write-Host "Uploading release assets to draft $Tag"
$uploadArgs = @("release", "upload", $Tag, "--clobber") + @($resolvedAssets)
Invoke-Gh -Arguments $uploadArgs | Out-Null

# Verify the draft has exactly the expected non-empty assets before publishing.
$draftResult = Invoke-Gh -Arguments @("release", "view", $Tag, "--json", "isDraft,url,assets")
$draft = Get-ReleasePayload -Json $draftResult.Output
if ($null -eq $draft) { throw "gh release view returned no data for draft $Tag" }
Assert-ReleaseAssets -Release $draft -ExpectedDraft $true

Write-Host "Publishing release $Tag"
Invoke-Gh -Arguments @("release", "edit", $Tag, "--draft=false") | Out-Null

$publishedResult = Invoke-Gh -Arguments @("release", "view", $Tag, "--json", "isDraft,url,assets")
$published = Get-ReleasePayload -Json $publishedResult.Output
if ($null -eq $published) { throw "gh release view returned no data after publishing $Tag" }
Assert-ReleaseAssets -Release $published -ExpectedDraft $false
Write-Host "Published release $Tag : $($published.url)"
