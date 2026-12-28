param(
    [Parameter(Mandatory = $true)]
    [string]$Ffmpeg,
    [string]$StockFfmpeg = ""
)

$ErrorActionPreference = "Stop"
$ffmpeg = (Resolve-Path -LiteralPath $Ffmpeg).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("borncompress-lean-smoke-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work -Force | Out-Null

$script:Passed = 0
$script:Failed = 0

function Assert-Check {
    param([bool]$Condition, [string]$Name)
    if ($Condition) {
        $script:Passed++
        Write-Host "[PASS] $Name"
    } else {
        $script:Failed++
        Write-Host "[FAIL] $Name"
    }
}

function Invoke-Ffmpeg {
    param([string]$Exe, [string[]]$Arguments)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $lines = & $Exe @Arguments 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    [pscustomobject]@{ Code = $code; Text = ($lines -join "`n") }
}

function Get-NvencProbeResult {
    param([int]$ExitCode, [string]$Output)
    if ($ExitCode -eq 0) {
        return [pscustomobject]@{ Ok = $true; Reason = "succeeded" }
    }
    $knownErrors = @(
        @{ Name = "missing NVENC driver library"; Pattern = "Cannot load nvEncodeAPI64\.dll" },
        @{ Name = "missing CUDA driver library"; Pattern = "Cannot load nvcuda\.dll" },
        @{ Name = "missing NVENC driver symbol"; Pattern = "Cannot load NvEncodeAPI" },
        @{ Name = "NVIDIA driver too old"; Pattern = "The minimum required Nvidia driver for nvenc is .* or newer" },
        @{ Name = "NVIDIA driver too old"; Pattern = "Driver does not support the required nvenc API version\." },
        @{ Name = "no CUDA capable devices"; Pattern = "No CUDA capable devices found" },
        @{ Name = "no NVENC capable devices"; Pattern = "No capable devices found" },
        @{ Name = "CUDA driver/GPU init failed"; Pattern = "cu(Init\(0\)|DeviceGetCount) failed -> CUDA_ERROR_" },
        @{ Name = "NVENC session unavailable"; Pattern = "OpenEncodeSessionEx failed: (no encode device|unsupported device|incompatible client key)" },
        @{ Name = "GPU does not support NVENC"; Pattern = "does not support NVENC|Provided device doesn't support required NVENC features" }
    )
    foreach ($entry in $knownErrors) {
        if ($Output -match $entry.Pattern) {
            return [pscustomobject]@{ Ok = $true; Reason = "recognized missing-driver/GPU error: " + $entry.Name }
        }
    }
    $firstLine = ($Output -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -First 1)
    if (-not $firstLine) { $firstLine = "no output" }
    return [pscustomobject]@{ Ok = $false; Reason = "unrecognized failure: " + $firstLine.Trim() }
}

function Test-ListName {
    param([string]$ListText, [string]$Name)
    $escaped = [regex]::Escape($Name)
    return [bool]($ListText -match "(?m)^\s*\S+\s+$escaped(\s|,|$)")
}

function Test-DemuxerName {
    param([string]$ListText, [string]$Name)
    $escaped = [regex]::Escape($Name)
    return [bool]($ListText -match "(?m)^\s*D\S*\s+$escaped(\s|,|$)")
}

function Get-DurationSeconds {
    param([string]$Text)
    $match = [regex]::Match($Text, "Duration: (\d{2}):(\d{2}):(\d{2}(?:\.\d+)?)")
    if (-not $match.Success) { return $null }
    return [double]$match.Groups[1].Value * 3600 + [double]$match.Groups[2].Value * 60 + [double]$match.Groups[3].Value
}

function Get-ProbeText {
    param([string]$Path)
    $result = Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-i", $Path)
    Assert-Check ($result.Code -ne 0) ("probe exits non-zero: " + (Split-Path -Leaf $Path))
    return $result.Text
}

function Get-PeImports {
    param([string]$Path)
    $bytes = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($bytes, 0x3C)
    if ([Text.Encoding]::ASCII.GetString($bytes, $pe, 4) -ne "PE`0`0") { throw "Not a PE file: $Path" }
    $coff = $pe + 4
    $sections = [BitConverter]::ToUInt16($bytes, $coff + 2)
    $optionalSize = [BitConverter]::ToUInt16($bytes, $coff + 16)
    $optional = $coff + 20
    if ([BitConverter]::ToUInt16($bytes, $optional) -ne 0x20B) { throw "Not a PE32+ file: $Path" }
    $dataDir = $optional + 112
    $importRva = [BitConverter]::ToUInt32($bytes, $dataDir + 8)
    $sectionTable = $optional + $optionalSize
    $sectionList = @()
    for ($i = 0; $i -lt $sections; $i++) {
        $offset = $sectionTable + $i * 40
        $sectionList += [pscustomobject]@{
            Va      = [BitConverter]::ToUInt32($bytes, $offset + 12)
            Size    = [Math]::Max([BitConverter]::ToUInt32($bytes, $offset + 8), [BitConverter]::ToUInt32($bytes, $offset + 16))
            RawPtr  = [BitConverter]::ToUInt32($bytes, $offset + 20)
        }
    }
    function Convert-RvaToOffset([uint32]$Rva) {
        foreach ($section in $sectionList) {
            if ($Rva -ge $section.Va -and $Rva -lt ($section.Va + $section.Size)) {
                return [int]($Rva - $section.Va + $section.RawPtr)
            }
        }
        throw "RVA 0x$('{0:X}' -f $Rva) is outside the PE sections"
    }
    $names = New-Object System.Collections.Generic.List[string]
    $descriptor = Convert-RvaToOffset $importRva
    while ($true) {
        $nameRva = [BitConverter]::ToUInt32($bytes, $descriptor + 12)
        if ($nameRva -eq 0) { break }
        $nameOffset = Convert-RvaToOffset $nameRva
        $end = $nameOffset
        while ($bytes[$end] -ne 0) { $end++ }
        $names.Add([Text.Encoding]::ASCII.GetString($bytes, $nameOffset, $end - $nameOffset))
        $descriptor += 20
    }
    return @($names | Sort-Object -Unique)
}

try {
    $version = Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-version")
    Assert-Check ($version.Code -eq 0 -and $version.Text -match "ffmpeg version 9\.1") "ffmpeg reports version 9.1"
    Assert-Check ($version.Text -match "--enable-libdav1d" -and $version.Text -match "--enable-libx264" -and $version.Text -match "--enable-gpl") "build enables libdav1d, libx264 (GPL)"
    Assert-Check ($version.Text -match "--disable-network") "build disables network"

    $decoders = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-decoders")).Text
    foreach ($name in @("libdav1d", "av1", "h264", "hevc", "vp9", "vp8", "mpeg4", "mpeg2video", "aac", "mp3", "flac", "vorbis", "opus", "mjpeg")) {
        Assert-Check (Test-ListName $decoders $name) "decoder listed: $name"
    }

    $demuxers = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-demuxers")).Text
    foreach ($name in @("mov,mp4,m4a,3gp,3g2,mj2", "matroska,webm", "avi", "flv", "mpegts", "mp3", "wav", "flac", "ogg", "image2")) {
        Assert-Check (Test-DemuxerName $demuxers $name) "demuxer listed: $name"
    }

    $encoders = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-encoders")).Text
    foreach ($name in @("libx264", "h264_nvenc", "aac", "mjpeg")) {
        Assert-Check (Test-ListName $encoders $name) "encoder listed: $name"
    }
    $unexpected = @()
    foreach ($name in @("libx265", "libvpx", "libvpx-vp9", "libaom-av1", "libsvtav1", "libopus", "libmp3lame", "libfdk_aac", "pcm_s16le", "png")) {
        if (Test-ListName $encoders $name) { $unexpected += $name }
    }
    Assert-Check ($unexpected.Count -eq 0) ("unnecessary encoders absent" + $(if ($unexpected.Count) { ": found " + ($unexpected -join ", ") } else { "" }))

    $muxers = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-muxers")).Text
    foreach ($name in @("mp4", "matroska", "null", "image2")) {
        Assert-Check ([bool]($muxers -match "(?m)^\s*E\S*\s+.*\b$([regex]::Escape($name))\b")) "muxer listed: $name"
    }

    $filters = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-filters")).Text
    foreach ($name in @("color", "testsrc2", "sine", "scale")) {
        Assert-Check (Test-ListName $filters $name) "filter listed: $name"
    }

    $devices = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-devices")).Text
    Assert-Check (Test-ListName $devices "lavfi") "lavfi device listed"

    $protocols = (Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-protocols")).Text
    function Test-ProtocolName([string]$ListText, [string]$Name) {
        $escaped = [regex]::Escape($Name)
        return [bool]($ListText -match "(?m)^\s*$escaped\s*$")
    }
    foreach ($name in @("file", "pipe")) {
        Assert-Check (Test-ProtocolName $protocols $name) "protocol listed: $name"
    }
    $networkProtocols = @()
    foreach ($name in @("http", "https", "rtmp", "rtmps", "tcp", "udp", "tls", "ftp", "srt", "rtsp", "prompeg")) {
        if (Test-ProtocolName $protocols $name) { $networkProtocols += $name }
    }
    Assert-Check ($networkProtocols.Count -eq 0) ("network protocols absent" + $(if ($networkProtocols.Count) { ": found " + ($networkProtocols -join ", ") } else { "" }))

    $imports = Get-PeImports $ffmpeg
    $allowedImports = @(
        "KERNEL32.dll", "USER32.dll", "ADVAPI32.dll", "SHELL32.dll", "ole32.dll", "oleaut32.dll",
        "msvcrt.dll", "ucrtbase.dll", "bcrypt.dll", "crypt32.dll", "ntdll.dll", "ws2_32.dll",
        "winmm.dll", "gdi32.dll", "comdlg32.dll", "comctl32.dll", "secur32.dll", "iphlpapi.dll",
        "dbghelp.dll", "psapi.dll", "shlwapi.dll", "avicap32.dll"
    )
    $outside = @($imports | Where-Object { $allowedImports -notcontains $_ -and $_ -notmatch "^api-ms-win-" })
    Assert-Check ($imports.Count -gt 0 -and $outside.Count -eq 0) ("DLL imports are Windows system DLLs only: " + ($imports -join ", ") + $(if ($outside.Count) { " [unexpected: " + ($outside -join ", ") + "]" } else { "" }))

    $probe = Invoke-Ffmpeg $ffmpeg @("-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:s=256x144:r=1", "-frames:v", "1", "-c:v", "h264_nvenc", "-preset", "p1", "-rc", "vbr", "-tune", "hq", "-multipass", "fullres", "-f", "null", "-")
    $probeResult = Get-NvencProbeResult -ExitCode $probe.Code -Output $probe.Text
    Assert-Check $probeResult.Ok ("NVENC lavfi probe: " + $probeResult.Reason + " (exit " + $probe.Code + ")")
    if (-not $probeResult.Ok) {
        Write-Host ("NVENC probe diagnostics (exit " + $probe.Code + "):")
        Write-Host $(if ($probe.Text.Trim()) { $probe.Text.Trim() } else { "(no output)" })
    }

    $sourceMp4 = Join-Path $work "source.mp4"
    $encode = Invoke-Ffmpeg $ffmpeg @(
        "-y", "-hide_banner", "-loglevel", "info",
        "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30:duration=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2",
        "-c:v", "libx264", "-preset", "faster", "-b:v", "300k", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "128k", $sourceMp4
    )
    Assert-Check ($encode.Code -eq 0 -and (Test-Path -LiteralPath $sourceMp4)) "encode H.264 + AAC MP4"
    Assert-Check ($encode.Text -match "time=\d{2}:\d{2}:\d{2}\.\d{2}") "encode reports progress time="
    Assert-Check ((Get-Item -LiteralPath $sourceMp4).Length -gt 20000) "encoded MP4 is non-trivial"

    $probeText = Get-ProbeText $sourceMp4
    Assert-Check ([bool]($probeText -match "Video: h264")) "probe detects H.264 video"
    Assert-Check ([bool]($probeText -match "Audio: aac")) "probe detects AAC audio"
    $sourceDuration = Get-DurationSeconds $probeText
    Assert-Check ($null -ne $sourceDuration -and $sourceDuration -gt 1.8 -and $sourceDuration -lt 2.4) ("probe duration ~2s (" + $sourceDuration + ")")

    $decode = Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $sourceMp4, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")
    Assert-Check ($decode.Code -eq 0) "decode H.264 + AAC MP4"

    $audioDecode = Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $sourceMp4, "-vn", "-c:a", "aac", "-f", "null", "-")
    Assert-Check ($audioDecode.Code -eq 0) "decode AAC audio stream"

    $sourceMkv = Join-Path $work "source.mkv"
    $mkv = Invoke-Ffmpeg $ffmpeg @("-y", "-hide_banner", "-loglevel", "error", "-i", $sourceMp4, "-c", "copy", $sourceMkv)
    Assert-Check ($mkv.Code -eq 0 -and (Test-Path -LiteralPath $sourceMkv)) "remux MP4 to MKV"

    $remuxed = Join-Path $work "remuxed.mp4"
    $remux = Invoke-Ffmpeg $ffmpeg @("-y", "-hide_banner", "-loglevel", "error", "-i", $sourceMkv, "-c", "copy", "-movflags", "+faststart", $remuxed)
    Assert-Check ($remux.Code -eq 0 -and (Test-Path -LiteralPath $remuxed)) "remux MKV to MP4 (-c copy -movflags +faststart)"
    $remuxProbe = Get-ProbeText $remuxed
    Assert-Check ([bool]($remuxProbe -match "Audio: aac")) "remuxed MP4 keeps AAC audio"
    Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $remuxed, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")).Code -eq 0) "decode remuxed MP4"

    $trimmed = Join-Path $work "trimmed.mp4"
    $trim = Invoke-Ffmpeg $ffmpeg @(
        "-y", "-hide_banner", "-loglevel", "info",
        "-ss", "0.500", "-i", $sourceMp4, "-t", "1.000",
        "-c:v", "libx264", "-preset", "faster", "-b:v", "300k",
        "-fps_mode", "passthrough", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "128k", $trimmed
    )
    Assert-Check ($trim.Code -eq 0 -and (Test-Path -LiteralPath $trimmed)) "trim encode (-ss/-t, -fps_mode passthrough)"
    Assert-Check ($trim.Text -match "time=\d{2}:\d{2}:\d{2}\.\d{2}") "trim encode reports progress"
    $trimDuration = Get-DurationSeconds (Get-ProbeText $trimmed)
    Assert-Check ($null -ne $trimDuration -and $trimDuration -gt 0.8 -and $trimDuration -lt 1.3) ("trimmed duration ~1s (" + $trimDuration + ")")
    Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $trimmed, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")).Code -eq 0) "decode trimmed MP4"

    $frame = Join-Path $work "frame.jpg"
    $extract = Invoke-Ffmpeg $ffmpeg @("-y", "-hide_banner", "-loglevel", "error", "-ss", "0.500", "-i", $sourceMp4, "-frames:v", "1", "-vf", "scale=960:540:force_original_aspect_ratio=decrease", "-q:v", "4", $frame)
    Assert-Check ($extract.Code -eq 0 -and (Test-Path -LiteralPath $frame)) "extract JPEG preview"
    if (Test-Path -LiteralPath $frame) {
        $frameBytes = [IO.File]::ReadAllBytes($frame)
        $jpegMagic = $frameBytes.Length -gt 3 -and $frameBytes[0] -eq 0xFF -and $frameBytes[1] -eq 0xD8 -and $frameBytes[2] -eq 0xFF
        Assert-Check ($jpegMagic -and $frameBytes.Length -gt 500) "extracted frame is JPEG"
        Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $frame, "-c:v", "mjpeg", "-f", "null", "-")).Code -eq 0) "decode JPEG preview"
    }

    if ($StockFfmpeg) {
        $stock = (Resolve-Path -LiteralPath $StockFfmpeg).Path
        Write-Host "-- Optional stock-generated format samples --"

        $hevc = Join-Path $work "hevc.mov"
        $gen = Invoke-Ffmpeg $stock @(
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=24:duration=1",
            "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=44100:duration=1",
            "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "64k", $hevc
        )
        if ($gen.Code -eq 0) {
            $hevcProbe = Get-ProbeText $hevc
            Assert-Check ([bool]($hevcProbe -match "Video: hevc") -and [bool]($hevcProbe -match "Audio: aac")) "probe HEVC + AAC MOV"
            Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $hevc, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")).Code -eq 0) "decode HEVC + AAC MOV"
        } else {
            Assert-Check $false ("stock ffmpeg could not generate HEVC sample: " + $gen.Text.Trim())
        }

        $vp9 = Join-Path $work "vp9.webm"
        $gen = Invoke-Ffmpeg $stock @(
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=24:duration=1",
            "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=1",
            "-c:v", "libvpx-vp9", "-b:v", "150k", "-deadline", "realtime", "-cpu-used", "8",
            "-c:a", "libopus", "-b:a", "48k", $vp9
        )
        if ($gen.Code -eq 0) {
            $vp9Probe = Get-ProbeText $vp9
            Assert-Check ([bool]($vp9Probe -match "Video: vp9") -and [bool]($vp9Probe -match "Audio: opus")) "probe VP9 + Opus WebM"
            Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $vp9, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")).Code -eq 0) "decode VP9 + Opus WebM"
        } else {
            Assert-Check $false ("stock ffmpeg could not generate VP9 sample: " + $gen.Text.Trim())
        }

        $av1 = Join-Path $work "av1.mkv"
        $gen = Invoke-Ffmpeg $stock @(
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc2=size=160x120:rate=10:duration=1",
            "-c:v", "libaom-av1", "-usage", "realtime", "-cpu-used", "8", "-row-mt", "1", "-threads", "4",
            "-crf", "45", "-b:v", "0", "-pix_fmt", "yuv420p", $av1
        )
        if ($gen.Code -eq 0) {
            $av1Probe = Get-ProbeText $av1
            Assert-Check ([bool]($av1Probe -match "Video: av1")) "probe AV1 MKV"
            Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-c:v", "libdav1d", "-i", $av1, "-c:v", "libx264", "-preset", "ultrafast", "-f", "null", "-")).Code -eq 0) "decode AV1 via libdav1d"
        } else {
            Assert-Check $false ("stock ffmpeg could not generate AV1 sample: " + $gen.Text.Trim())
        }

        $mpeg4 = Join-Path $work "mpeg4.avi"
        $gen = Invoke-Ffmpeg $stock @(
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=24:duration=1",
            "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=44100:duration=1",
            "-c:v", "mpeg4", "-q:v", "5", "-c:a", "libmp3lame", "-b:a", "64k", $mpeg4
        )
        if ($gen.Code -eq 0) {
            $mpeg4Probe = Get-ProbeText $mpeg4
            Assert-Check ([bool]($mpeg4Probe -match "Video: mpeg4") -and [bool]($mpeg4Probe -match "Audio: mp3")) "probe MPEG-4 + MP3 AVI"
            Assert-Check ((Invoke-Ffmpeg $ffmpeg @("-v", "error", "-i", $mpeg4, "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", "null", "-")).Code -eq 0) "decode MPEG-4 + MP3 AVI"
        } else {
            Assert-Check $false ("stock ffmpeg could not generate MPEG-4 AVI sample: " + $gen.Text.Trim())
        }
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ("Smoke tests: {0} passed, {1} failed" -f $script:Passed, $script:Failed)
if ($script:Failed -gt 0) { exit 1 }
