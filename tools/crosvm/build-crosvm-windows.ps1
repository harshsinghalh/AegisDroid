<#
.SYNOPSIS
Builds pinned google/crosvm for Windows x64 (WHPX + 2D presenter patches) and stages runtime DLLs.
Audits PE imports with dumpbin when available and skips non-redistributable debug CRT DLLs if unused.
#>
param(
    [string]$Commit = "80376d9fc557e3d6a43de84f43a93e49e535d5dd",
    [string]$WorkDir = "$env:TEMP\aegis-crosvm-src",
    [string]$OutDir = "staged-crosvm"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Resolve-Path (Join-Path $ScriptDir "..\..")
$ResolvedOut = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RepoRoot $OutDir }

foreach ($tool in @("git", "cargo", "cmake", "ninja", "protoc")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "Required build tool not found on PATH: $tool"
    }
}

if (-not (Test-Path (Join-Path $WorkDir ".git"))) {
    New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
    git clone --filter=blob:none --no-checkout https://github.com/google/crosvm.git $WorkDir
}

git -C $WorkDir fetch --depth 1 origin $Commit
git -C $WorkDir checkout --force $Commit
git -C $WorkDir clean -fdx
git -C $WorkDir submodule update --init --recursive --depth 1

$Patches = @(
    "0001-windows-2d-presenter-followup.patch",
    "0002-windows-multi-display.patch",
    "0003-windows-per-scanout-touch-device.patch",
    "0004-windows-virtio-input-nonblocking-read.patch"
)

foreach ($patchName in $Patches) {
    $patchPath = Join-Path $ScriptDir $patchName
    if (-not (Test-Path $patchPath)) {
        throw "Missing patch file: $patchPath"
    }
    git -C $WorkDir apply --check $patchPath
    git -C $WorkDir apply $patchPath
}

Push-Location $WorkDir
try {
    $env:CMAKE_BUILD_TYPE = "Release"
    cargo build --release --no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"
} finally {
    Pop-Location
}

$ReleaseDir = Join-Path $WorkDir "target\release"
$ExeSrc = Join-Path $ReleaseDir "crosvm.exe"
if (-not (Test-Path $ExeSrc)) {
    throw "Build finished without producing $ExeSrc"
}

if (Test-Path $ResolvedOut) {
    Remove-Item -Recurse -Force $ResolvedOut
}
New-Item -ItemType Directory -Force -Path $ResolvedOut | Out-Null
Copy-Item -Force $ExeSrc (Join-Path $ResolvedOut "crosvm.exe")

# Inspect PE imports when dumpbin is present (standard MSVC build tools / runner).
$DumpbinPath = $null
$DumpbinCmd = Get-Command dumpbin -ErrorAction SilentlyContinue
if ($DumpbinCmd) {
    $DumpbinPath = $DumpbinCmd.Source
} else {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -property installationPath
        if ($vsPath) {
            $found = Get-ChildItem -Path "$vsPath\VC\Tools\MSVC" -Filter "dumpbin.exe" -Recurse -ErrorAction SilentlyContinue |
                Where-Object { $_.FullName -like "*Hostx64\x64*" } |
                Select-Object -First 1
            if ($found) { $DumpbinPath = $found.FullName }
        }
    }
}

$ImportedDlls = New-Object System.Collections.Generic.HashSet[string]([System.StringComparer]::OrdinalIgnoreCase)
$PeReport = @{}

function Add-PeImports([string]$BinaryPath) {
    if (-not $DumpbinPath) { return }
    $out = & $DumpbinPath /nologo /dependents $BinaryPath 2>$null
    $deps = @()
    foreach ($line in $out) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^[A-Za-z0-9_.\-]+\.dll$') {
            $deps += $trimmed
            [void]$ImportedDlls.Add($trimmed)
        }
    }
    $PeReport[(Split-Path -Leaf $BinaryPath)] = $deps
}

Add-PeImports (Join-Path $ResolvedOut "crosvm.exe")

$DebugCrtNames = @("ucrtbased.dll", "vcruntime140d.dll", "vcruntime140_1d.dll", "msvcp140d.dll")
$SkippedDebugDlls = @()

# Pass 1: Stage non-debug runtime DLLs and record their PE imports.
Get-ChildItem -Path $ReleaseDir -Filter "*.dll" | ForEach-Object {
    if ($DebugCrtNames -contains $_.Name.ToLowerInvariant()) {
        return
    }
    Copy-Item -Force $_.FullName (Join-Path $ResolvedOut $_.Name)
    Add-PeImports (Join-Path $ResolvedOut $_.Name)
}

# Pass 2: Stage a debug CRT DLL only if crosvm.exe or a staged DLL actually imports it.
Get-ChildItem -Path $ReleaseDir -Filter "*.dll" | ForEach-Object {
    if ($DebugCrtNames -notcontains $_.Name.ToLowerInvariant()) {
        return
    }
    if (-not $DumpbinPath -or $ImportedDlls.Contains($_.Name)) {
        Write-Warning "Retaining $($_.Name) because PE import audit indicates it is required (or dumpbin unavailable)."
        Copy-Item -Force $_.FullName (Join-Path $ResolvedOut $_.Name)
    } else {
        Write-Host "Skipping unused debug CRT DLL: $($_.Name)"
        $SkippedDebugDlls += $_.Name
    }
}

$Hash = (Get-FileHash -Algorithm SHA256 (Join-Path $ResolvedOut "crosvm.exe")).Hash.ToLowerInvariant()
Set-Content -Path (Join-Path $ResolvedOut "crosvm.sha256") -Value "$Hash  crosvm.exe" -NoNewline

$StagedFiles = Get-ChildItem -Path $ResolvedOut -File | ForEach-Object { $_.Name } | Sort-Object
@{
    commit = $Commit
    patches = $Patches
    sha256 = $Hash
    files = $StagedFiles
    skippedDebugDlls = $SkippedDebugDlls
    peImports = $PeReport
} | ConvertTo-Json -Depth 5 | Set-Content -Path (Join-Path $ResolvedOut "manifest.json")

Write-Host "Staged crosvm.exe ($Hash) and $($StagedFiles.Count) file(s); skipped $($SkippedDebugDlls.Count) unused debug CRT DLL(s)."
