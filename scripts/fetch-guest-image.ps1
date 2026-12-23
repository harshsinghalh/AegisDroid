#Requires -Version 5.1
<#
.SYNOPSIS
    Downloads and verifies AegisDroid open-source Android guest images and prepares GPT composite disk metadata.

.DESCRIPTION
    Supports the dual verified upstream manifest from PROJECT.md:
      - aosp-x86_64-api36 (default): Google AOSP x86_64 API 36 rev 2 zip (verified by upstream SHA-1, then records local SHA-256).
      - bliss-os-x86_64-v16.9.7 (optional): Bliss OS v16.9.7 Generic FOSS ISO (verified by upstream SHA-256).
    Also accepts an opt-in local Cuttlefish zip via -LocalCuttlefishZip and -BuildId.

    Uses atomic .part staging, removes .part on error or checksum mismatch, checks free disk space,
    and writes a GPT composite disk plan including the mandatory 1 MiB frp partition required by
    Android PersistentDataBlockService under crosvm on Windows.
    Does NOT use Bliss OS AUTO_INSTALL (interactive prompt issue on Bliss OS 16).
#>
[CmdletBinding()]
param(
    [ValidateSet("aosp-x86_64-api36", "bliss-os-x86_64-v16.9.7")]
    [string]$ImageId = "aosp-x86_64-api36",

    [string]$OutputDir = (Join-Path $PWD "guest-images"),

    [string]$LocalCuttlefishZip = "",

    [string]$BuildId = "",

    [switch]$AcceptAndroidSdkLicense,

    [switch]$PrepareGptLayout,

    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Verified upstream dual manifest (matches PROJECT.md and crates/vmm-core/src/image_manifest.rs).
$Manifest = @{
    "aosp-x86_64-api36" = @{
        Id                = "aosp-x86_64-api36"
        Label             = "AOSP x86_64 System Image (API 36 rev 2)"
        Version           = "36_r02"
        AndroidApi        = 36
        Url               = "https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip"
        FileName          = "x86_64-36_r02.zip"
        SizeBytes         = [int64]844217077
        ChecksumAlgorithm = "SHA1"
        ExpectedChecksum  = "829c076e8ff448a336097ae25a355b495ba36e2c"
        License           = "android-sdk-license"
        Notes             = "Verified against Google sys-img2-3.xml SHA-1; computes and stores local SHA-256 record after verification."
        Partitions        = @("misc", "boot_a", "boot_b", "init_boot_a", "init_boot_b", "vendor_boot_a", "vendor_boot_b", "vbmeta_a", "vbmeta_b", "super", "userdata", "metadata", "frp")
    }
    "bliss-os-x86_64-v16.9.7" = @{
        Id                = "bliss-os-x86_64-v16.9.7"
        Label             = "Bliss OS x86_64 v16.9.7 Generic FOSS (Optional)"
        Version           = "16.9.7"
        AndroidApi        = 33
        Url               = "https://sourceforge.net/projects/blissos-x86/files/Official/BlissOS16/FOSS/Generic/Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso/download"
        FileName          = "Bliss-v16.9.7-x86_64-OFFICIAL-foss-20241011.iso"
        SizeBytes         = [int64]2342518784
        ChecksumAlgorithm = "SHA256"
        ExpectedChecksum  = "735cb962ec6bd92b62eb82a812831a38d79a0dfdf12b7973d2d0f7ab001ba68e"
        License           = "Apache-2.0 / GPL-2.0 (upstream ISO components)"
        Notes             = "Verified against upstream .iso.sha256. Direct disk assembly only; avoids Bliss OS 16 interactive AUTO_INSTALL."
        Partitions        = @("iso", "userdata", "frp")
    }
}

# GPT partition plan mirroring crates/vmm-core/src/gpt.rs default_android_partitions().
$DefaultGptPartitions = @(
    @{ name = "misc"; sizeMiB = 1 },
    @{ name = "boot_a"; sizeMiB = 64 },
    @{ name = "boot_b"; sizeMiB = 64 },
    @{ name = "init_boot_a"; sizeMiB = 8 },
    @{ name = "init_boot_b"; sizeMiB = 8 },
    @{ name = "vendor_boot_a"; sizeMiB = 64 },
    @{ name = "vendor_boot_b"; sizeMiB = 64 },
    @{ name = "vbmeta_a"; sizeMiB = 1 },
    @{ name = "vbmeta_b"; sizeMiB = 1 },
    @{ name = "vbmeta_system_a"; sizeMiB = 1 },
    @{ name = "vbmeta_system_b"; sizeMiB = 1 },
    @{ name = "vbmeta_vendor_dlkm_a"; sizeMiB = 1 },
    @{ name = "vbmeta_vendor_dlkm_b"; sizeMiB = 1 },
    @{ name = "vbmeta_system_dlkm_a"; sizeMiB = 1 },
    @{ name = "vbmeta_system_dlkm_b"; sizeMiB = 1 },
    @{ name = "super"; sizeMiB = 8192 },
    @{ name = "userdata"; sizeMiB = 2048 },
    @{ name = "metadata"; sizeMiB = 64 },
    @{ name = "frp"; sizeMiB = 1; required = $true; reason = "Prevents PersistentDataBlockService system_server crash under crosvm" }
)

function Write-Info([string]$Message) {
    Write-Host "[fetch-guest-image] $Message"
}

function Assert-FreeDiskSpace([string]$TargetPath, [int64]$RequiredBytes) {
    $resolvedRoot = [System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($TargetPath))
    if ([string]::IsNullOrWhiteSpace($resolvedRoot)) {
        return
    }
    $drive = New-Object System.IO.DriveInfo($resolvedRoot)
    # Require download size + 2 GiB headroom for extraction and overlay staging.
    $needed = $RequiredBytes + ([int64]2 * 1024 * 1024 * 1024)
    if ($drive.AvailableFreeSpace -lt $needed) {
        $availGb = [Math]::Round($drive.AvailableFreeSpace / 1GB, 2)
        $needGb = [Math]::Round($needed / 1GB, 2)
        throw "Insufficient disk space on ${resolvedRoot}: ${availGb} GiB free, ${needGb} GiB required."
    }
    Write-Info ("Disk headroom OK on {0} ({1:N2} GiB free)" -f $resolvedRoot, ($drive.AvailableFreeSpace / 1GB))
}

function Write-GptLayoutPlan([string]$TargetDir, [string]$SourceImageId, [string]$ImageFilePath, [string]$LocalSha256) {
    $planPath = Join-Path $TargetDir "$SourceImageId.gpt-layout.json"
    $sectorSize = 512
    $alignSectors = 2048 # 1 MiB alignment
    $firstUsableLba = [int64]34
    $cursor = $alignSectors
    $entries = @()

    foreach ($part in $DefaultGptPartitions) {
        $sectors = [int64]$part.sizeMiB * $alignSectors
        $firstLba = $cursor
        $lastLba = $firstLba + $sectors - 1
        $cursor = $lastLba + 1
        $entries += [ordered]@{
            name      = $part.name
            sizeMiB   = $part.sizeMiB
            sizeBytes = [int64]$part.sizeMiB * 1024 * 1024
            firstLba  = $firstLba
            lastLba   = $lastLba
        }
    }

    $plan = [ordered]@{
        schemaVersion      = "1.0.0"
        imageId            = $SourceImageId
        imageFile          = $ImageFilePath
        imageLocalSha256   = $LocalSha256
        sectorSize         = $sectorSize
        alignSectors       = $alignSectors
        firstUsableLba     = $firstUsableLba
        totalSectorsMin    = $cursor + 34
        frpPartitionMiB    = 1
        frpRationale       = "Android PersistentDataBlockService expects /dev/block/by-name/frp during boot."
        blissAutoInstall   = $false
        crosvmNotes        = @(
            "Invoke crosvm run-mp (never bare run with --block on Windows).",
            "Omit --virtio-snd, --shared-dir, and --net slirp on Windows.",
            "Pass kernel path positionally at the end of argv.",
            "Order --block flags before virtio-console flags."
        )
        partitions         = $entries
    }

    $plan | ConvertTo-Json -Depth 6 | Set-Content -Path $planPath -Encoding UTF8
    Write-Info "Wrote GPT composite disk layout plan: $planPath"
    return $planPath
}

function Invoke-FileHashHex([string]$Path, [string]$Algorithm) {
    $hash = Get-FileHash -Path $Path -Algorithm $Algorithm
    return $hash.Hash.ToLowerInvariant()
}

# Handle opt-in local Cuttlefish zip import.
if (-not [string]::IsNullOrWhiteSpace($LocalCuttlefishZip)) {
    if ([string]::IsNullOrWhiteSpace($BuildId)) {
        throw "Parameter -BuildId is required when using -LocalCuttlefishZip."
    }
    $resolvedZip = [System.IO.Path]::GetFullPath($LocalCuttlefishZip)
    if ($DryRun) {
        Write-Info "DRY RUN: would inspect local Cuttlefish archive '$resolvedZip' (build ID '$BuildId') and record SHA-256 + GPT+frp plan in '$OutputDir'."
        exit 0
    }
    if (-not (Test-Path -LiteralPath $resolvedZip -PathType Leaf)) {
        throw "Local Cuttlefish archive not found: $resolvedZip"
    }
    if (-not (Test-Path -LiteralPath $OutputDir)) {
        New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
    }
    $fileInfo = Get-Item -LiteralPath $resolvedZip
    $sha256 = Invoke-FileHashHex -Path $resolvedZip -Algorithm "SHA256"
    $recordPath = Join-Path $OutputDir "cuttlefish-$BuildId.sha256.json"
    $record = [ordered]@{
        schemaVersion = "1.0.0"
        imageId       = "cuttlefish-local-$BuildId"
        buildId       = $BuildId
        sourcePath    = $resolvedZip
        sizeBytes     = $fileInfo.Length
        localSha256   = $sha256
        verifiedAtUtc = [DateTime]::UtcNow.ToString("o")
        note          = "User-supplied Cuttlefish archive (unauthenticated direct ci.android.com zips return empty/404)."
    }
    $record | ConvertTo-Json -Depth 4 | Set-Content -Path $recordPath -Encoding UTF8
    Write-Info "Recorded local Cuttlefish SHA-256: $sha256"
    Write-Info "Wrote record: $recordPath"
    Write-GptLayoutPlan -TargetDir $OutputDir -SourceImageId "cuttlefish-local-$BuildId" -ImageFilePath $resolvedZip -LocalSha256 $sha256 | Out-Null
    exit 0
}

$entry = $Manifest[$ImageId]
if ($null -eq $entry) {
    throw "Unknown -ImageId '$ImageId'."
}

$destPath = Join-Path $OutputDir $entry.FileName
$partPath = "$destPath.part"
$recordPath = "$destPath.verified.json"

Write-Info "Selected: $($entry.Label)"
Write-Info "URL: $($entry.Url)"
Write-Info ("Expected size: {0:N0} bytes ({1:N2} MiB)" -f $entry.SizeBytes, ($entry.SizeBytes / 1MB))
Write-Info "Expected $($entry.ChecksumAlgorithm): $($entry.ExpectedChecksum)"
Write-Info "License: $($entry.License)"
Write-Info "Note: $($entry.Notes)"

if ($DryRun) {
    Write-Info "DRY RUN: would stage download to '$partPath', verify $($entry.ChecksumAlgorithm), compute local SHA-256, atomically move to '$destPath', and write GPT+frp layout plan."
    Write-Info "DRY RUN: AUTO_INSTALL is intentionally disabled for Bliss OS 16."
    if ($PrepareGptLayout) {
        if (-not (Test-Path -LiteralPath $OutputDir)) {
            New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
        }
        Write-GptLayoutPlan -TargetDir $OutputDir -SourceImageId $entry.Id -ImageFilePath $destPath -LocalSha256 "pending_download" | Out-Null
    }
    exit 0
}

if ($entry.Id -eq "aosp-x86_64-api36" -and -not $AcceptAndroidSdkLicense) {
    throw "AOSP image requires accepting '$($entry.License)'. Review Google's license terms and re-run with -AcceptAndroidSdkLicense."
}

if (-not (Test-Path -LiteralPath $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

Assert-FreeDiskSpace -TargetPath $OutputDir -RequiredBytes $entry.SizeBytes

if (Test-Path -LiteralPath $destPath -PathType Leaf) {
    Write-Info "Existing file found at '$destPath'. Re-verifying $($entry.ChecksumAlgorithm)..."
    $existingHash = Invoke-FileHashHex -Path $destPath -Algorithm $entry.ChecksumAlgorithm
    if ($existingHash -eq $entry.ExpectedChecksum) {
        $localSha256 = Invoke-FileHashHex -Path $destPath -Algorithm "SHA256"
        Write-Info "Existing file passed $($entry.ChecksumAlgorithm). Local SHA-256: $localSha256"
        Write-GptLayoutPlan -TargetDir $OutputDir -SourceImageId $entry.Id -ImageFilePath $destPath -LocalSha256 $localSha256 | Out-Null
        exit 0
    }
    Write-Info "Existing file digest mismatch ($existingHash). Removing stale file before re-downloading."
    Remove-Item -LiteralPath $destPath -Force
}

if (Test-Path -LiteralPath $partPath) {
    Remove-Item -LiteralPath $partPath -Force
}

try {
    Write-Info "Downloading to atomic staging file: $partPath"
    $progressPrev = $ProgressPreference
    $ProgressPreference = "SilentlyContinue"
    try {
        Invoke-WebRequest -Uri $entry.Url -OutFile $partPath -UseBasicParsing
    } finally {
        $ProgressPreference = $progressPrev
    }

    $downloadedInfo = Get-Item -LiteralPath $partPath
    if ($downloadedInfo.Length -ne $entry.SizeBytes) {
        throw "Size mismatch: got $($downloadedInfo.Length) bytes, expected $($entry.SizeBytes) bytes."
    }

    Write-Info "Verifying upstream $($entry.ChecksumAlgorithm) digest..."
    $actualHash = Invoke-FileHashHex -Path $partPath -Algorithm $entry.ChecksumAlgorithm
    if ($actualHash -ne $entry.ExpectedChecksum) {
        throw "$($entry.ChecksumAlgorithm) mismatch: got $actualHash, expected $($entry.ExpectedChecksum)."
    }

    $localSha256 = Invoke-FileHashHex -Path $partPath -Algorithm "SHA256"
    Move-Item -LiteralPath $partPath -Destination $destPath -Force

    $record = [ordered]@{
        schemaVersion          = "1.0.0"
        imageId                = $entry.Id
        version                = $entry.Version
        androidApi             = $entry.AndroidApi
        url                    = $entry.Url
        filePath               = $destPath
        sizeBytes              = $downloadedInfo.Length
        upstreamAlgorithm      = $entry.ChecksumAlgorithm
        verifiedUpstreamDigest = $actualHash
        localSha256            = $localSha256
        license                = $entry.License
        verifiedAtUtc          = [DateTime]::UtcNow.ToString("o")
    }
    $record | ConvertTo-Json -Depth 4 | Set-Content -Path $recordPath -Encoding UTF8

    Write-Info "Verified and moved to: $destPath"
    Write-Info "Local SHA-256: $localSha256"
    Write-Info "Verification record: $recordPath"

    Write-GptLayoutPlan -TargetDir $OutputDir -SourceImageId $entry.Id -ImageFilePath $destPath -LocalSha256 $localSha256 | Out-Null
} catch {
    if (Test-Path -LiteralPath $partPath) {
        Remove-Item -LiteralPath $partPath -Force -ErrorAction SilentlyContinue
        Write-Info "Removed failed staging file: $partPath"
    }
    throw
}
