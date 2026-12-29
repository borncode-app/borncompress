param(
    [Parameter(Mandatory = $true)][string]$ProductId,
    [Parameter(Mandatory = $true)][string]$Package,
    [long]$UploadTimeoutSeconds = 300,
    [Alias('PollIntervalSeconds')][double]$CommitPollIntervalSeconds = 30,
    [Alias('PollLimitSeconds')][double]$CommitPollLimitSeconds = 600
)

# Submits a Store package without replacing or deleting a pending submission.
# msstore publish deletes an existing PendingApplicationSubmission when the app has a
# published submission, so this script examines the pending submission first:
# - PendingDelete package entries are ignored (msstore publish marks the old package
#   PendingDelete when updating a submission and adds the new package with a blank version
#   and FileName set to the local file's leaf name);
# - an accepted submission (PreProcessing/Certification/PendingPublication/Publishing/
#   Published/Release) already containing the local package exits 0 without submitting, so
#   a failed release job can be rerun; a matching accepted last-published submission exits
#   0 the same way;
# - a matching pending submission still in CommitStarted is polled every
#   CommitPollIntervalSeconds (default 30) up to CommitPollLimitSeconds (default 600):
#   accepted status skips, CommitFailed/other status stops, and CommitStarted at the limit
#   stops with a re-run-in-a-few-minutes message; a non-matching CommitStarted stops at once;
# - a non-PendingDelete package matches when its Version equals the local package version,
#   or, when its Version is blank, when its leaf FileName equals the submitted package's
#   leaf file name;
# - uncommitted drafts, failed submissions, or an accepted submission without a matching
#   package stop with their status reported (a person may review/delete a draft in Partner
#   Center);
# - uncommitted and failed submissions never skip, even if a package matches.
# msstore publish waits for commit processing to start, then returns; it does not wait for
# certification.
# Store credentials are configured by the caller; this script never receives them.

$ErrorActionPreference = 'Stop'
if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
    $PSNativeCommandUseErrorActionPreference = $false
}

if ([string]::IsNullOrWhiteSpace($ProductId)) { throw 'ProductId is required' }
if ([string]::IsNullOrWhiteSpace($Package)) { throw 'Package is required' }
if ($UploadTimeoutSeconds -lt 100 -or $UploadTimeoutSeconds -gt 100000) {
    throw 'UploadTimeoutSeconds must be between 100 and 100000'
}
if ($CommitPollIntervalSeconds -lt 0) { throw 'CommitPollIntervalSeconds must be zero or positive' }
if ($CommitPollLimitSeconds -lt 0) { throw 'CommitPollLimitSeconds must be zero or positive' }
$resolvedPackage = (Resolve-Path -LiteralPath $Package -ErrorAction Stop).Path
if (-not (Test-Path -LiteralPath $resolvedPackage -PathType Leaf)) {
    throw "Store package is not a file: $Package"
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-MsixVersion {
    param([Parameter(Mandatory = $true)][string]$Path)

    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        $entry = $zip.GetEntry('AppxManifest.xml')
        if ($null -eq $entry -or $entry.Length -le 0) {
            throw "Store package has no AppxManifest.xml: $Path"
        }
        $reader = [IO.StreamReader]::new($entry.Open())
        try {
            [xml]$doc = $reader.ReadToEnd()
        } finally {
            $reader.Dispose()
        }
    } finally {
        $zip.Dispose()
    }
    $version = [string]$doc.Package.Identity.Version
    if ($version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
        throw "Store package Identity Version must look like A.B.C.D: '$version'"
    }
    return $version
}

if (-not ('BornCompress.MsStoreCliRunner' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;

namespace BornCompress
{
    public sealed class MsStoreCliResult
    {
        public int ExitCode;
        public string Output;
        public string Error;
    }

    public static class MsStoreCliRunner
    {
        private static string Quote(string arg)
        {
            if (arg == null) return "\"\"";
            if (arg.Length > 0 && arg.IndexOfAny(new char[] { ' ', '\t', '\n', '\v', '"' }) < 0) return arg;
            StringBuilder sb = new StringBuilder();
            sb.Append('"');
            int backslashes = 0;
            for (int i = 0; i < arg.Length; i++)
            {
                char c = arg[i];
                if (c == '\\')
                {
                    backslashes++;
                }
                else if (c == '"')
                {
                    sb.Append('\\', backslashes * 2 + 1);
                    sb.Append('"');
                    backslashes = 0;
                }
                else
                {
                    if (backslashes > 0)
                    {
                        sb.Append('\\', backslashes);
                        backslashes = 0;
                    }
                    sb.Append(c);
                }
            }
            if (backslashes > 0) sb.Append('\\', backslashes * 2);
            sb.Append('"');
            return sb.ToString();
        }

        private static void Pump(StreamReader reader, StringBuilder capture, TextWriter echo, bool doEcho, object echoLock)
        {
            char[] buffer = new char[512];
            int count;
            while ((count = reader.Read(buffer, 0, buffer.Length)) > 0)
            {
                lock (capture)
                {
                    capture.Append(buffer, 0, count);
                }
                if (doEcho)
                {
                    lock (echoLock)
                    {
                        try
                        {
                            echo.Write(buffer, 0, count);
                            echo.Flush();
                        }
                        catch
                        {
                        }
                    }
                }
            }
        }

        public static MsStoreCliResult Run(string fileName, string[] arguments, bool echoOutput, bool echoError)
        {
            string argLine = "";
            for (int i = 0; i < arguments.Length; i++)
            {
                if (i > 0) argLine += " ";
                argLine += Quote(arguments[i]);
            }
            string ext = Path.GetExtension(fileName).ToLowerInvariant();
            if (ext == ".cmd" || ext == ".bat")
            {
                string comspec = Environment.GetEnvironmentVariable("ComSpec");
                if (String.IsNullOrEmpty(comspec)) comspec = "cmd.exe";
                argLine = "/d /s /c \"\"" + fileName + "\" " + argLine + "\"";
                fileName = comspec;
            }
            ProcessStartInfo info = new ProcessStartInfo(fileName, argLine);
            info.UseShellExecute = false;
            info.CreateNoWindow = true;
            info.RedirectStandardOutput = true;
            info.RedirectStandardError = true;
            info.StandardOutputEncoding = Encoding.UTF8;
            info.StandardErrorEncoding = Encoding.UTF8;
            StringBuilder outBuf = new StringBuilder();
            StringBuilder errBuf = new StringBuilder();
            object echoLock = new object();
            using (Process process = new Process())
            {
                process.StartInfo = info;
                process.Start();
                Thread outThread = new Thread(delegate() { Pump(process.StandardOutput, outBuf, Console.Out, echoOutput, echoLock); });
                Thread errThread = new Thread(delegate() { Pump(process.StandardError, errBuf, Console.Error, echoError, echoLock); });
                outThread.IsBackground = true;
                errThread.IsBackground = true;
                outThread.Start();
                errThread.Start();
                process.WaitForExit();
                outThread.Join();
                errThread.Join();
                MsStoreCliResult result = new MsStoreCliResult();
                result.ExitCode = process.ExitCode;
                lock (outBuf) { result.Output = outBuf.ToString(); }
                lock (errBuf) { result.Error = errBuf.ToString(); }
                return result;
            }
        }
    }
}
'@
}

$msStoreCommand = Get-Command msstore -ErrorAction Stop | Select-Object -First 1
$script:MsStorePath = $msStoreCommand.Path
if ([string]::IsNullOrWhiteSpace($script:MsStorePath)) { $script:MsStorePath = $msStoreCommand.Source }
if ([string]::IsNullOrWhiteSpace($script:MsStorePath)) { throw 'Could not resolve the msstore command' }

function Invoke-MsStore {
    param(
        [Parameter(Mandatory = $true)][string[]]$Arguments,
        [switch]$EchoOutput,
        [switch]$OutputErrorDetail
    )

    # Stream progress/status output as it arrives while capturing both streams.
    # Output is captured separately for JSON; -EchoOutput also streams stdout (used for publish).
    # -OutputErrorDetail is only for publish, whose stdout may be streamed; JSON commands never
    # echo or include stdout on failure because submission JSON contains a SAS FileUploadUrl.
    $result = [BornCompress.MsStoreCliRunner]::Run($script:MsStorePath, [string[]]$Arguments, [bool]$EchoOutput.IsPresent, $true)
    if ($result.ExitCode -ne 0) {
        $detail = $result.Error.Trim()
        if ([string]::IsNullOrWhiteSpace($detail) -and $OutputErrorDetail.IsPresent) {
            $detail = $result.Output.Trim()
        }
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = '(no output)' }
        throw "msstore $($Arguments -join ' ') failed with exit code $($result.ExitCode): $detail"
    }
    return $result
}

function Get-StoreSubmission {
    param(
        [Parameter(Mandatory = $true)][string]$Id,
        [Parameter(Mandatory = $true)][string]$ExpectedId,
        [Parameter(Mandatory = $true)][string]$Context
    )

    $result = Invoke-MsStore -Arguments @('--output-stream', 'stderr', 'submission', 'get', $Id)
    try {
        $submission = $result.Output | ConvertFrom-Json
    } catch {
        throw "msstore submission get did not return JSON for $Id"
    }
    if ($null -eq $submission) { throw "msstore submission get returned no submission for $Id" }
    $submissionId = [string]$submission.Id
    if ([string]::IsNullOrWhiteSpace($submissionId)) {
        throw "msstore submission get returned no submission Id for $Id"
    }
    if ($submissionId -ne $ExpectedId) {
        throw "msstore submission get returned submission $submissionId, expected $Context submission $ExpectedId"
    }
    $status = [string]$submission.Status
    if ([string]::IsNullOrWhiteSpace($status)) {
        throw "Store $Context submission $submissionId has no status; refusing to submit"
    }
    $packages = @()
    if ($null -ne $submission.ApplicationPackages) {
        foreach ($packageEntry in @($submission.ApplicationPackages)) {
            if ($null -eq $packageEntry) { continue }
            $packages += [pscustomobject]@{
                Version    = [string]$packageEntry.Version
                FileStatus = [string]$packageEntry.FileStatus
                FileName   = [string]$packageEntry.FileName
            }
        }
    }
    return [pscustomobject]@{
        Id       = $submissionId
        Status   = $status
        Packages = $packages
        Json     = $submission
    }
}

function Get-PackageSummary {
    param($Packages)
    $parts = @()
    foreach ($package in $Packages) {
        $version = $package.Version
        if ([string]::IsNullOrWhiteSpace($version)) { $version = '(blank)' }
        $fileStatus = $package.FileStatus
        if ([string]::IsNullOrWhiteSpace($fileStatus)) { $fileStatus = '(none)' }
        $fileName = $package.FileName
        if ([string]::IsNullOrWhiteSpace($fileName)) { $fileName = '(none)' }
        $parts += "FileName=$fileName FileStatus=$fileStatus Version=$version"
    }
    if ($parts.Count -eq 0) { return '(none)' }
    return ($parts -join '; ')
}

function Get-SubmissionSummary {
    param($Submission)
    $packages = Get-PackageSummary -Packages $Submission.Packages
    return "submission $($Submission.Id) status=$($Submission.Status) packages=[$packages]"
}

function Get-SubmissionErrors {
    param($Submission)
    $parts = @()
    if ($null -ne $Submission.Json.StatusDetails -and $null -ne $Submission.Json.StatusDetails.Errors) {
        foreach ($errorItem in @($Submission.Json.StatusDetails.Errors)) {
            $itemParts = @()
            if (-not [string]::IsNullOrWhiteSpace([string]$errorItem.Code)) { $itemParts += [string]$errorItem.Code }
            if (-not [string]::IsNullOrWhiteSpace([string]$errorItem.Details)) { $itemParts += [string]$errorItem.Details }
            if ($itemParts.Count -gt 0) { $parts += ($itemParts -join ': ') }
        }
    }
    if ($parts.Count -eq 0) { return '' }
    return " Errors: $($parts -join '; ')"
}

function Test-AcceptedStatus {
    param([string]$Status)
    return (@('PreProcessing', 'Certification', 'PendingPublication', 'Publishing', 'Published', 'Release') -contains $Status)
}

function Test-PackageMatch {
    param(
        [Parameter(Mandatory = $true)]$Submission,
        [Parameter(Mandatory = $true)][string]$PackageVersion,
        [Parameter(Mandatory = $true)][string]$PackageFileName
    )
    foreach ($package in $Submission.Packages) {
        if ($package.FileStatus -eq 'PendingDelete') { continue }
        if (-not [string]::IsNullOrWhiteSpace($package.Version)) {
            if ($package.Version -eq $PackageVersion) { return $true }
            continue
        }
        if (-not [string]::IsNullOrWhiteSpace($package.FileName)) {
            $entryFileName = [IO.Path]::GetFileName($package.FileName)
            if ([string]::Equals($entryFileName, $PackageFileName, [StringComparison]::OrdinalIgnoreCase)) {
                return $true
            }
        }
    }
    return $false
}

Write-Host "Reading package version from $resolvedPackage"
$packageVersion = Get-MsixVersion -Path $resolvedPackage
$packageFileName = [IO.Path]::GetFileName($resolvedPackage)
Write-Host "Checking Microsoft Store product $ProductId for pending or published submissions (local package $packageFileName, version $packageVersion)"

$appsResult = Invoke-MsStore -Arguments @('--output-stream', 'stderr', 'apps', 'get', $ProductId)
try {
    $app = $appsResult.Output | ConvertFrom-Json
} catch {
    throw "msstore apps get did not return JSON for $ProductId"
}
if ($null -eq $app -or @($app.PSObject.Properties.Name) -notcontains 'PendingApplicationSubmission') {
    throw "msstore apps get did not return the expected application record for $ProductId"
}

$pending = $app.PendingApplicationSubmission
$pendingId = ''
if ($null -ne $pending -and $null -ne $pending.Id) { $pendingId = [string]$pending.Id }

if (-not [string]::IsNullOrWhiteSpace($pendingId)) {
    Write-Host "Product $ProductId has pending submission $pendingId; checking its status"
    $submission = Get-StoreSubmission -Id $ProductId -ExpectedId $pendingId -Context 'pending'
    $summary = Get-SubmissionSummary -Submission $submission
    Write-Host "Pending Store $summary; local package is $packageFileName (version $packageVersion)"

    if ($submission.Status -eq 'CommitStarted') {
        if (-not (Test-PackageMatch -Submission $submission -PackageVersion $packageVersion -PackageFileName $packageFileName)) {
            $packages = Get-PackageSummary -Packages $submission.Packages
            throw "Microsoft Store pending submission $($submission.Id) is CommitStarted with packages [$packages], which do not match local package $packageFileName (version $packageVersion). Refusing to submit over or replace it; check Partner Center and wait for it to finish."
        }
        Write-Host "Microsoft Store pending submission $($submission.Id) is CommitStarted; polling every $CommitPollIntervalSeconds seconds for up to $CommitPollLimitSeconds seconds."
        $commitPollTimer = [Diagnostics.Stopwatch]::StartNew()
        while ($submission.Status -eq 'CommitStarted') {
            $remainingMs = ($CommitPollLimitSeconds * 1000.0) - $commitPollTimer.Elapsed.TotalMilliseconds
            if ($remainingMs -le 0) {
                throw "Microsoft Store pending submission $($submission.Id) is still CommitStarted after polling for $CommitPollLimitSeconds seconds. Re-run in a few minutes."
            }
            $sleepMs = [int][Math]::Min([Math]::Max(1.0, $CommitPollIntervalSeconds * 1000.0), $remainingMs)
            if ($sleepMs -gt 0) { Start-Sleep -Milliseconds $sleepMs }
            $submission = Get-StoreSubmission -Id $ProductId -ExpectedId $pendingId -Context 'pending'
            $summary = Get-SubmissionSummary -Submission $submission
            Write-Host "Pending Store $summary; local package is $packageFileName (version $packageVersion)"
        }
    }

    if (Test-AcceptedStatus -Status $submission.Status) {
        if (Test-PackageMatch -Submission $submission -PackageVersion $packageVersion -PackageFileName $packageFileName) {
            Write-Host "Microsoft Store pending submission already covers local package $packageFileName (version $packageVersion) with status $($submission.Status); skipping msstore publish."
            exit 0
        }
        $packages = Get-PackageSummary -Packages $submission.Packages
        throw "Microsoft Store pending submission $($submission.Id) is $($submission.Status) with packages [$packages], which do not match local package $packageFileName (version $packageVersion). Refusing to submit over or replace it; check Partner Center and wait for it to finish."
    }

    $errors = Get-SubmissionErrors -Submission $submission
    if (@('PendingCommit', 'Draft') -contains $submission.Status) {
        throw "Microsoft Store pending submission $($submission.Id) is an uncommitted draft (status $($submission.Status)).$errors Automation never deletes submissions; after checking it in Partner Center, a person may delete the uncommitted draft by hand and re-run."
    }
    if ($submission.Status -eq 'CommitFailed') {
        throw "Microsoft Store pending submission $($submission.Id) failed to commit (status CommitFailed).$errors Automation never deletes submissions; after checking the failure in Partner Center, a person may delete this CommitFailed draft by hand and re-run."
    }
    throw "Microsoft Store pending submission $($submission.Id) has status $($submission.Status).$errors Refusing to submit over or replace it; check it in Partner Center. Automation never deletes submissions."
}

$lastPublished = $app.LastPublishedApplicationSubmission
$lastPublishedId = ''
if ($null -ne $lastPublished -and $null -ne $lastPublished.Id) { $lastPublishedId = [string]$lastPublished.Id }
if (-not [string]::IsNullOrWhiteSpace($lastPublishedId)) {
    Write-Host "No pending submission; checking last published submission $lastPublishedId"
    $lastSubmission = Get-StoreSubmission -Id $ProductId -ExpectedId $lastPublishedId -Context 'last published'
    Write-Host "Last published Store $(Get-SubmissionSummary -Submission $lastSubmission)"
    if ((Test-AcceptedStatus -Status $lastSubmission.Status) -and (Test-PackageMatch -Submission $lastSubmission -PackageVersion $packageVersion -PackageFileName $packageFileName)) {
        Write-Host "Microsoft Store last published submission already covers local package $packageFileName (version $packageVersion) with status $($lastSubmission.Status); skipping msstore publish."
        exit 0
    }
} else {
    Write-Host "No pending or last published submission recorded for product $ProductId; continuing with publish"
}

Write-Host "Submitting $resolvedPackage to Microsoft Store product $ProductId"
$publishResult = Invoke-MsStore -Arguments @(
    '--output-stream', 'stderr', 'publish', $resolvedPackage, '--appId', $ProductId, '--uploadTimeout', [string]$UploadTimeoutSeconds
) -EchoOutput -OutputErrorDetail
Write-Host "Microsoft Store submission committed for product $ProductId"
