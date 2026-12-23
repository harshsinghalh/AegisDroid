<#
.SYNOPSIS
Builds pinned google/crosvm for Windows x64 (WHPX + 2D presenter patches) and stages runtime DLLs.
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
    cargo build --release --no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"
} finally {
    Pop-Location
}

$ReleaseDir = Join-Path $WorkDir "target\release"
$ExeSrc = Join-Path $ReleaseDir "crosvm.exe"
if (-not (Test-Path $ExeSrc)) {
    throw "Build finished without producing $ExeSrc"
}

New-Item -ItemType Directory -Force -Path $ResolvedOut | Out-Null
Copy-Item -Force $ExeSrc (Join-Path $ResolvedOut "crosvm.exe")

# Stage runtime DLLs emitted alongside crosvm.exe
Get-ChildItem -Path $ReleaseDir -Filter "*.dll" | ForEach-Object {
    Copy-Item -Force $_.FullName (Join-Path $ResolvedOut $_.Name)
}

$Hash = (Get-FileHash -Algorithm SHA256 (Join-Path $ResolvedOut "crosvm.exe")).Hash.ToLowerInvariant()
Set-Content -Path (Join-Path $ResolvedOut "crosvm.sha256") -Value "$Hash  crosvm.exe" -NoNewline

# Write metadata manifest
$StagedFiles = Get-ChildItem -Path $ResolvedOut -File | ForEach-Object { $_.Name } | Sort-Object
@{
    commit = $Commit
    patches = $Patches
    sha256 = $Hash
    files = $StagedFiles
} | ConvertTo-Json -Depth 4 | Set-Content -Path (Join-Path $ResolvedOut "manifest.json")

Write-Host "Staged crosvm.exe ($Hash) and $($StagedFiles.Count) file(s) into $ResolvedOut"
