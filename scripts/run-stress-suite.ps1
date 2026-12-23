#Requires -Version 5.1
<#
.SYNOPSIS
    Runs the AegisDroid Windows WHPX stress suite and writes docs/benchmarks/latest.json plus a Markdown summary.

.DESCRIPTION
    Executes stress-bench.exe across host-summary, boot-resume, balloon-idle, soak, multi-instance,
    zero-orphan, and ai-unload suites (or -Suite all). Optionally invokes scripts/capture-media.mjs
    when -CaptureMedia is passed.

    If Windows Hypervisor Platform (WHPX) or crosvm.exe is unavailable, records status
    "pending_windows_whpx_hardware" honestly with remediation steps and never fabricates metrics.
#>
[CmdletBinding()]
param(
    [ValidateSet("all", "host-summary", "boot-resume", "balloon-idle", "soak", "multi-instance", "zero-orphan", "ai-unload")]
    [string]$Suite = "all",

    [int]$DurationSecs = 1800,

    [string]$CrosvmPath = "",

    [string]$GuestImagePath = "",

    [string]$StressBenchExe = (Join-Path $PWD "target\release\stress-bench.exe"),

    [string]$OutJson = (Join-Path $PWD "docs\benchmarks\latest.json"),

    [string]$OutMarkdown = (Join-Path $PWD "docs\benchmarks\latest.md"),

    [switch]$CaptureMedia
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Write-Log([string]$Message) {
    Write-Host "[run-stress-suite] $Message"
}

function Test-WhpxReady {
    $isWin = ($env:OS -eq "Windows_NT")
    if (-not $isWin) {
        return [pscustomobject]@{
            IsWindows        = $false
            HypervisorPresent = $false
            WhpxFeature      = "DisabledOrNonWindows"
            Reason           = "Current OS is not Windows; WHPX requires Windows 10 22H2+ or Windows 11 x64."
        }
    }

    $hypervisor = $false
    try {
        $cs = Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop
        $hypervisor = [bool]$cs.HypervisorPresent
    } catch {
        $hypervisor = $false
    }

    $whpxState = "Unknown"
    try {
        $feat = Get-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -ErrorAction Stop
        $whpxState = [string]$feat.State
    } catch {
        $whpxState = "NeedsElevationToQuery"
    }

    $ready = $hypervisor -and ($whpxState -eq "Enabled" -or $whpxState -eq "NeedsElevationToQuery")
    $reason = if ($ready) {
        "HypervisorPresent=True."
    } elseif (-not $hypervisor) {
        "HypervisorPresent is False. Enable CPU virtualization in UEFI/BIOS and run: Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -All"
    } else {
        "HypervisorPlatform feature state is '$whpxState'. Enable it in Windows Features or elevated PowerShell and reboot."
    }

    return [pscustomobject]@{
        IsWindows         = $true
        HypervisorPresent = $hypervisor
        WhpxFeature       = $whpxState
        Reason            = $reason
    }
}

$outDir = Split-Path -Parent $OutJson
if (-not [string]::IsNullOrWhiteSpace($outDir) -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

$whpx = Test-WhpxReady
$crosvmFound = (-not [string]::IsNullOrWhiteSpace($CrosvmPath)) -and (Test-Path -LiteralPath $CrosvmPath -PathType Leaf)
$imageFound = (-not [string]::IsNullOrWhiteSpace($GuestImagePath)) -and (Test-Path -LiteralPath $GuestImagePath -PathType Leaf)
$benchFound = Test-Path -LiteralPath $StressBenchExe -PathType Leaf

$cpuName = "unknown"
$cores = [Environment]::ProcessorCount
$ramTotalMb = 0
$osVer = [System.Environment]::OSVersion.VersionString
if ($whpx.IsWindows) {
    try {
        $cpuObj = Get-CimInstance -ClassName Win32_Processor | Select-Object -First 1
        if ($cpuObj) { $cpuName = [string]$cpuObj.Name }
        $csObj = Get-CimInstance -ClassName Win32_ComputerSystem
        if ($csObj) { $ramTotalMb = [int][Math]::Round($csObj.TotalPhysicalMemory / 1MB) }
    } catch {
        # Leave defaults if CIM query is blocked.
    }
}

$blockers = @()
if (-not $whpx.HypervisorPresent) { $blockers += $whpx.Reason }
if (-not $crosvmFound) { $blockers += "crosvm.exe not found (pass -CrosvmPath <path-to-crosvm.exe> from release bundle or build-crosvm-windows)." }
if (-not $imageFound) { $blockers += "Guest image not found (run scripts/fetch-guest-image.ps1 -ImageId aosp-x86_64-api36 -AcceptAndroidSdkLicense and pass -GuestImagePath)." }
if (-not $benchFound) { $blockers += "stress-bench.exe not found at '$StressBenchExe' (run: cargo build --release -p stress-bench)." }

$mediaStatus = "skipped"
if ($CaptureMedia) {
    $nodeCmd = Get-Command node -ErrorAction SilentlyContinue
    if ($nodeCmd) {
        Write-Log "Running scripts/capture-media.mjs..."
        & $nodeCmd.Source "scripts/capture-media.mjs"
        if ($LASTEXITCODE -eq 0) {
            $mediaStatus = "captured"
        } else {
            $mediaStatus = "failed_exit_$LASTEXITCODE"
        }
    } else {
        Write-Log "Node.js not found; skipping media capture."
        $mediaStatus = "skipped_no_node"
    }
}

if ($blockers.Count -gt 0) {
    Write-Log "WHPX live run prerequisites missing; writing honest pending_windows_whpx_hardware report:"
    foreach ($b in $blockers) {
        Write-Log "  - $b"
    }

    $pendingReport = [ordered]@{
        schemaVersion = "1.0.0"
        generatedAt   = [DateTime]::UtcNow.ToString("o")
        environment   = [ordered]@{
            os          = if ($whpx.IsWindows) { "windows" } else { "non-windows" }
            osVersion   = $osVer
            cpu         = $cpuName
            cores       = $cores
            ramTotalMb  = $ramTotalMb
            gpu         = "unmeasured_pending_whpx"
            kvmPresent  = $false
            whpxPresent = $whpx.HypervisorPresent
            captureMode = "windows_whpx_pending_setup"
        }
        status = "pending_windows_whpx_hardware"
        setupBlockers = $blockers
        mediaCapture = $mediaStatus
        measuredHostUiMetrics = [ordered]@{
            chromeUiHeapUsedMb             = [ordered]@{ value = $null; target = "< 120"; unit = "MB"; status = "pending_run" }
            metallicBtnMousemoveRerenders  = [ordered]@{ value = $null; target = "0"; unit = "renders"; status = "pending_run" }
            liquidGlassPassP95Ms           = [ordered]@{ value = $null; target = "<= 1.5"; unit = "ms"; status = "pending_run" }
            sidebarDragFrameP95Ms          = [ordered]@{ value = $null; target = "<= 16.67"; unit = "ms"; status = "pending_run" }
            rustUnitTestsPassed            = [ordered]@{ value = $null; status = "pending_run" }
            parityCasesPassed              = [ordered]@{ value = $null; status = "pending_run" }
        }
        whpxHypervisorMetrics = [ordered]@{
            coldBootMedian5xMs           = [ordered]@{ value = $null; target = "< 6000"; unit = "ms"; status = "pending_windows_whpx_hardware" }
            warmSnapshotResumeMedian5xMs = [ordered]@{ value = $null; target = "< 1500"; unit = "ms"; status = "pending_windows_whpx_hardware" }
            idleBalloonReclaimedMb       = [ordered]@{ value = $null; target = ">= 50% idle reclaim"; unit = "MB"; status = "pending_windows_whpx_hardware" }
            soakMemoryGrowthMb           = [ordered]@{ value = $null; target = "< 50 over 30m"; unit = "MB"; status = "pending_windows_whpx_hardware" }
            multiInstanceBootOk          = [ordered]@{ value = $null; status = "pending_windows_whpx_hardware" }
            orphanProcessesAfterExit     = [ordered]@{ value = $null; target = "0"; unit = "count"; status = "pending_windows_whpx_hardware" }
            aiIdleUnloadResidualMb       = [ordered]@{ value = $null; target = "~0"; unit = "MB"; status = "pending_windows_whpx_hardware" }
        }
        competitorComparison = [ordered]@{
            bluestacks5 = [ordered]@{
                status = "pending_windows_whpx_hardware"
                note   = "No fabricated numbers. Populate only from side-by-side runs on identical WHPX hardware."
            }
        }
    }

    $pendingReport | ConvertTo-Json -Depth 8 | Set-Content -Path $OutJson -Encoding UTF8
    $mdLines = @(
        "# AegisDroid stress suite summary",
        "",
        "Status: ``pending_windows_whpx_hardware``",
        "Generated: $($pendingReport.generatedAt)",
        "Requested suite: ``$Suite``",
        "",
        "## Missing prerequisites",
        ""
    )
    foreach ($b in $blockers) {
        $mdLines += "- $b"
    }
    $mdLines += ""
    $mdLines += "No hypervisor metrics were recorded or estimated."
    $mdLines -join "`n" | Set-Content -Path $OutMarkdown -Encoding UTF8
    Write-Log "Wrote $OutJson and $OutMarkdown"
    exit 0
}

$suitesToRun = if ($Suite -eq "all") {
    @("host-summary", "boot-resume", "balloon-idle", "soak", "multi-instance", "zero-orphan", "ai-unload")
} else {
    @($Suite)
}

Write-Log "Running stress-bench.exe for suites: $($suitesToRun -join ', ')"
$env:AEGIS_CROSVM_PATH = $CrosvmPath
$env:AEGIS_GUEST_IMAGE = $GuestImagePath
$argsList = @(
    "--suite", $Suite,
    "--out", $OutJson,
    "--duration-secs", [string]$DurationSecs
)
$helpText = (& $StressBenchExe --help 2>&1 | Out-String)
if ($helpText -match "--crosvm-path") {
    $argsList += @("--crosvm-path", $CrosvmPath)
}
if ($helpText -match "--guest-image") {
    $argsList += @("--guest-image", $GuestImagePath)
}

& $StressBenchExe @argsList
if ($LASTEXITCODE -ne 0) {
    throw "stress-bench.exe exited with code $LASTEXITCODE."
}

$summaryMd = @(
    "# AegisDroid stress suite summary",
    "",
    "Generated: $([DateTime]::UtcNow.ToString("o"))",
    "Suite: ``$Suite`` (duration limit: ``${DurationSecs}s``)",
    "JSON report: ``$OutJson``",
    "Media capture: ``$mediaStatus``",
    "",
    "Review ``$OutJson`` for exact pass/fail and pending statuses before committing."
)
$summaryMd -join "`n" | Set-Content -Path $OutMarkdown -Encoding UTF8
Write-Log "Completed. Report saved to $OutJson and $OutMarkdown"
