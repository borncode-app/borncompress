# Stops commits on an outdated checkout and releases with a wrong or unrecorded version.
# Called by .githooks/pre-commit (no arguments) and .githooks/pre-push (-Tag, -Commit).
param(
    [string]$Tag,
    [string]$Commit
)

$ErrorActionPreference = 'Stop'
$problems = [System.Collections.Generic.List[string]]::new()

# The staged files for a commit, or the tagged files for a release.
function Read-Tracked([string]$Path) {
    $text = git show "${Commit}:$Path" 2>$null
    if ($LASTEXITCODE -ne 0) { return '' }
    $text -join "`n"
}

function Get-TrackedBinarySha256([string]$Path) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = 'git'
    $psi.Arguments = "show `"${Commit}:$Path`""
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($psi)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha.ComputeHash($process.StandardOutput.BaseStream)
        $null = $process.StandardError.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { return '' }
        [BitConverter]::ToString($hash).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
        $process.Dispose()
    }
}

$cargo = [regex]::Match((Read-Tracked 'native/Cargo.toml'), '(?ms)\[workspace\.package\].*?^version\s*=\s*"(\d+\.\d+\.\d+)"')
if (-not $cargo.Success) {
    Write-Host 'Release check: no X.Y.Z workspace version in native/Cargo.toml.'
    exit 1
}
$version = $cargo.Groups[1].Value
$escaped = [regex]::Escape($version)

# Every place that states the version.
foreach ($doc in 'AGENTS.md', 'CLAUDE.md') {
    if ((Read-Tracked $doc) -notmatch "\| Version \| $escaped \|") { $problems.Add("$doc does not say version $version.") }
}
if ((Read-Tracked 'shell_extension/AppxManifest.xml') -notmatch "\sVersion=`"$escaped\.0`"") {
    $problems.Add("shell_extension/AppxManifest.xml is not $version.0.")
}
$locked = [regex]::Matches((Read-Tracked 'native/Cargo.lock'), 'name = "borncompress-[a-z]+"\nversion = "([^"]+)"')
if ($locked.Count -eq 0 -or ($locked | Where-Object { $_.Groups[1].Value -ne $version })) {
    $problems.Add("native/Cargo.lock is not $version. Run cargo check.")
}

# Every version needs its release notes and decision entry.
if ((Read-Tracked 'docs/build/build-and-release.md') -notmatch "(?m)^``$escaped`` - \S") {
    $problems.Add("docs/build/build-and-release.md has no '$version' entry under Versioning.")
}
if ((Read-Tracked 'decisions.md') -notmatch "(?m)^## .*\($escaped\)\s*$") {
    $problems.Add("decisions.md has no heading ending in ($version).")
}

# The committed ffmpeg.exe must match the lean FFmpeg pin.
$ffmpegPin = [regex]::Match((Read-Tracked 'tools/lean-ffmpeg/ffmpeg-pin.txt'), '(?m)^FFMPEG_SHA256=([0-9a-f]{64})\s*$')
if (-not $ffmpegPin.Success) {
    $problems.Add('tools/lean-ffmpeg/ffmpeg-pin.txt has no valid FFMPEG_SHA256 pin.')
} else {
    $ffmpegSha = Get-TrackedBinarySha256 'ffmpeg.exe'
    if (-not $ffmpegSha) {
        $problems.Add('ffmpeg.exe is not committed.')
    } elseif ($ffmpegSha -ne $ffmpegPin.Groups[1].Value) {
        $problems.Add("ffmpeg.exe SHA-256 $ffmpegSha does not match tools/lean-ffmpeg/ffmpeg-pin.txt ($($ffmpegPin.Groups[1].Value)).")
    }
}

# GitHub decides which version is the latest, not this checkout.
$refs = git ls-remote --refs origin 'refs/heads/main' 'refs/tags/v*' 2>$null
$online = $LASTEXITCODE -eq 0
if (-not $online) {
    if ($Tag) { $problems.Add('Could not read the published tags from origin.') }
    else { Write-Host 'Release check: origin is unreachable, using local tags.' }
    $refs = git for-each-ref --format='%(objectname) %(refname)' 'refs/tags/v*'
}
$tags = $refs | ForEach-Object { if ($_ -match 'refs/tags/v(\d+\.\d+\.\d+)$') { [version]$Matches[1] } }
$latest = $tags | Sort-Object -Descending | Select-Object -First 1

if ($Tag) {
    if ($Tag -ne "v$version") { $problems.Add("Tag $Tag does not match version $version in native/Cargo.toml.") }
    if ($latest -and [version]$version -le $latest) { $problems.Add("$version is not newer than the published v$latest.") }
}
else {
    if ($latest -and [version]$version -lt $latest) {
        $problems.Add("This checkout is $version but v$latest is already published. Pull first.")
    }
    $main = $refs | Where-Object { $_ -match 'refs/heads/main$' } | ForEach-Object { ($_ -split '\s+')[0] }
    if ($main -and (git branch --show-current) -eq 'main') {
        git merge-base --is-ancestor $main HEAD 2>$null
        if ($LASTEXITCODE -ne 0) { $problems.Add('main is behind origin/main. Pull first.') }
    }
}

if ($problems.Count) {
    Write-Host 'Release check failed:'
    $problems | ForEach-Object { Write-Host "  - $_" }
    exit 1
}
exit 0
