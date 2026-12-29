param(
    [Parameter(Mandatory = $true)][string]$ProductId,
    [Parameter(Mandatory = $true)][string]$Package,
    [long]$UploadTimeoutSeconds = 300
)

# Submits a Store package without replacing or deleting a pending submission.
# msstore publish deletes an existing PendingApplicationSubmission when the app has a
# published submission, so this script examines the pending submission first:
# - a committed submission (commit/certification/publishing/published) for this exact
#   package version exits 0 without submitting, so a failed release job can be rerun;
# - a committed submission for another version, an uncommitted draft or a failed commit
#   stops with its status reported (a person may review/delete a draft in Partner Center);
# - a published submission for this exact package version exits 0 without submitting.
# publish waits for commit processing (CommitStarted) to finish, then returns; it does
# not wait for certification.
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
        [switch]$EchoOutput
    )

    # Stream progress/status output as it arrives while capturing both streams.
    # Output is captured separately for JSON; -EchoOutput also streams stdout (used for publish).
    $result = [BornCompress.MsStoreCliRunner]::Run($script:MsStorePath, [string[]]$Arguments, [bool]$EchoOutput.IsPresent, $true)
    if ($result.ExitCode -ne 0) {
        $detail = $result.Error.Trim()
        if ([string]::IsNullOrWhiteSpace($detail)) { $detail = $result.Output.Trim() }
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
    $versions = @()
    if ($null -ne $submission.ApplicationPackages) {
        $versions = @($submission.ApplicationPackages |
            ForEach-Object { [string]$_.Version } |
            Where-Object { -not [string]::IsNullOrWhiteSpace($_) } |
            Select-Object -Unique)
    }
    return [pscustomobject]@{
        Id       = $submissionId
        Status   = $status
        Versions = $versions
        Json     = $submission
    }
}

function Get-SubmissionSummary {
    param($Submission)
    $versions = '(none)'
    if ($Submission.Versions.Count -gt 0) { $versions = $Submission.Versions -join ', ' }
    return "submission $($Submission.Id) status=$($Submission.Status) package versions=$versions"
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

function Test-CommittedStatus {
    param([string]$Status)
    return (@('CommitStarted', 'PreProcessing', 'Certification', 'PendingPublication', 'Publishing', 'Published', 'Release') -contains $Status)
}

function Test-ExactPackageVersion {
    param($Submission, [string]$PackageVersion)
    if ($Submission.Versions.Count -eq 0) { return $false }
    foreach ($version in $Submission.Versions) {
        if ($version -ne $PackageVersion) { return $false }
    }
    return $true
}

Write-Host "Reading package version from $resolvedPackage"
$packageVersion = Get-MsixVersion -Path $resolvedPackage
Write-Host "Checking Microsoft Store product $ProductId for pending or published submissions (package version $packageVersion)"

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
    Write-Host "Pending Store $summary; local package version is $packageVersion"

    if (Test-CommittedStatus -Status $submission.Status) {
        if (Test-ExactPackageVersion -Submission $submission -PackageVersion $packageVersion) {
            Write-Host "Microsoft Store pending submission already covers package version $packageVersion (status $($submission.Status)); skipping msstore publish."
            exit 0
        }
        $versions = '(none)'
        if ($submission.Versions.Count -gt 0) { $versions = $submission.Versions -join ', ' }
        throw "Microsoft Store pending submission $($submission.Id) is $($submission.Status) for package version(s) $versions, not local package version $packageVersion. Refusing to submit over or replace it; check Partner Center and wait for it to finish."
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
    if ((Test-CommittedStatus -Status $lastSubmission.Status) -and (Test-ExactPackageVersion -Submission $lastSubmission -PackageVersion $packageVersion)) {
        Write-Host "Microsoft Store last submission already covers package version $packageVersion (status $($lastSubmission.Status)); skipping msstore publish."
        exit 0
    }
} else {
    Write-Host "No pending or last published submission recorded for product $ProductId; continuing with publish"
}

Write-Host "Submitting $resolvedPackage to Microsoft Store product $ProductId"
$publishResult = Invoke-MsStore -Arguments @(
    '--output-stream', 'stderr', 'publish', $resolvedPackage, '--appId', $ProductId, '--uploadTimeout', [string]$UploadTimeoutSeconds
) -EchoOutput
Write-Host "Microsoft Store submission committed for product $ProductId"
