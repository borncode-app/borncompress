param(
    [Parameter(Mandatory = $true)][string]$ProductId,
    [Parameter(Mandatory = $true)][string]$Package,
    [long]$UploadTimeoutSeconds = 300
)

# Submits a Store package without replacing a pending submission.
# msstore publish deletes an existing PendingApplicationSubmission when the app has a
# published submission, so check first and stop when any pending submission exists.
# publish waits for commit processing (CommitStarted) to finish, then returns; it does
# not wait for certification.

$ErrorActionPreference = 'Stop'
if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
    $PSNativeCommandUseErrorActionPreference = $false
}

if ([string]::IsNullOrWhiteSpace($ProductId)) { throw 'ProductId is required' }
if ([string]::IsNullOrWhiteSpace($Package)) { throw 'Package is required' }
if ($UploadTimeoutSeconds -lt 100 -or $UploadTimeoutSeconds -gt 100000) {
    throw 'UploadTimeoutSeconds must be between 100 and 100000'
}
$resolvedPackage = (Resolve-Path -LiteralPath $Package -ErrorAction Stop).Path
if (-not (Test-Path -LiteralPath $resolvedPackage -PathType Leaf)) {
    throw "Store package is not a file: $Package"
}

function Invoke-MsStore {
    param([Parameter(Mandatory = $true)][string[]]$Arguments)

    $stderrFile = [System.IO.Path]::GetTempFileName()
    try {
        $outputLines = & msstore @Arguments 2> $stderrFile
        $exitCode = $LASTEXITCODE
        $stderrText = ''
        if (Test-Path -LiteralPath $stderrFile) {
            $stderrText = Get-Content -LiteralPath $stderrFile -Raw
            if ($null -eq $stderrText) { $stderrText = '' }
        }
    } finally {
        Remove-Item -LiteralPath $stderrFile -Force -ErrorAction SilentlyContinue
    }
    $stdoutText = ''
    if ($null -ne $outputLines) {
        $stdoutText = (@($outputLines) | ForEach-Object { [string]$_ }) -join "`n"
    }
    if ($exitCode -ne 0) {
        $detail = $stderrText.Trim()
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = $stdoutText.Trim() }
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = '(no output)' }
        throw "msstore $($Arguments -join ' ') failed with exit code ${exitCode}: $detail"
    }
    return [pscustomobject]@{
        ExitCode = $exitCode
        Output   = $stdoutText
        Error    = $stderrText
    }
}

Write-Host "Checking Microsoft Store product $ProductId for pending submissions"
$appsResult = Invoke-MsStore -Arguments @('apps', 'get', $ProductId)
try {
    $app = $appsResult.Output | ConvertFrom-Json
} catch {
    throw "msstore apps get did not return JSON for $ProductId"
}
if ($null -eq $app -or @($app.PSObject.Properties.Name) -notcontains 'PendingApplicationSubmission') {
    throw "msstore apps get did not return the expected application record for $ProductId"
}
$pending = $app.PendingApplicationSubmission
if ($null -ne $pending -and -not [string]::IsNullOrWhiteSpace([string]$pending.Id)) {
    throw "Microsoft Store product $ProductId already has a pending submission (Id $($pending.Id)). Refusing to replace or delete it automatically; wait for the pending submission to finish, then re-run."
}
$appsError = $appsResult.Error.Trim()
if (-not [string]::IsNullOrWhiteSpace($appsError)) { Write-Host $appsError }

Write-Host "Submitting $resolvedPackage to Microsoft Store product $ProductId"
$publishResult = Invoke-MsStore -Arguments @(
    'publish', $resolvedPackage, '--appId', $ProductId, '--uploadTimeout', [string]$UploadTimeoutSeconds
)
$publishOutput = $publishResult.Output.Trim()
if (-not [string]::IsNullOrWhiteSpace($publishOutput)) { Write-Host $publishOutput }
$publishError = $publishResult.Error.Trim()
if (-not [string]::IsNullOrWhiteSpace($publishError)) { Write-Host $publishError }
Write-Host "Microsoft Store submission committed for product $ProductId"
