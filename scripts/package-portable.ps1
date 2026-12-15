<#
.SYNOPSIS
    Packages a verified, self-contained Windows portable zip for Phantom (x64 or arm64).
.DESCRIPTION
    1. Verifies the compiled phantom.exe PE machine header matches the requested architecture
       (0x8664 for x64 / AMD64, 0xAA64 for arm64 / ARM64).
    2. Bundles matching-architecture app-local MSVC CRT DLLs (never packing a 0-byte DirectML.dll).
    3. Stages starter config/docs (rules.md, playbook.md, .env.example, LICENSE, PORTABLE_README.txt,
       and models/README.txt for optional Layer 3 OmniParser v2 ONNX).
    4. Creates a clean top-level folder zip and outputs its SHA-256 checksum.
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("x64", "arm64")]
    [string]$Arch,

    [Parameter(Mandatory = $true)]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [string]$BinaryPath,

    [string]$OutDir = "dist-release"
)

$ErrorActionPreference = "Stop"

function Get-PeMachine {
    param([string]$Path)
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 64 -or $bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
        throw "Not a valid PE binary (missing MZ header): $Path"
    }
    $peOffset = [System.BitConverter]::ToInt32($bytes, 0x3C)
    if ($peOffset -lt 0 -or ($peOffset + 6) -gt $bytes.Length) {
        throw "Invalid PE header offset in: $Path"
    }
    if ($bytes[$peOffset] -ne 0x50 -or $bytes[$peOffset + 1] -ne 0x45 -or $bytes[$peOffset + 2] -ne 0 -or $bytes[$peOffset + 3] -ne 0) {
        throw "Missing PE signature in: $Path"
    }
    return [System.BitConverter]::ToUInt16($bytes, $peOffset + 4)
}

function Find-MatchingCrtDir {
    param(
        [string]$TargetArch,
        [uint16]$ExpectedMachine
    )
    $candidates = New-Object System.Collections.Generic.List[string]

    $vswherePaths = @(
        "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe",
        "${env:ProgramFiles}\Microsoft Visual Studio\Installer\vswhere.exe"
    )
    foreach ($vsw in $vswherePaths) {
        if (Test-Path $vsw) {
            $installs = & $vsw -all -products * -property installationPath 2>$null
            foreach ($inst in $installs) {
                if ([string]::IsNullOrWhiteSpace($inst)) { continue }
                $redistRoot = Join-Path $inst "VC\Redist\MSVC"
                if (Test-Path $redistRoot) {
                    $dirs = Get-ChildItem $redistRoot -Directory -ErrorAction SilentlyContinue |
                        Sort-Object Name -Descending
                    foreach ($d in $dirs) {
                        $archRoot = Join-Path $d.FullName $TargetArch
                        if (Test-Path $archRoot) {
                            Get-ChildItem $archRoot -Directory -Filter "Microsoft.VC*.CRT" -ErrorAction SilentlyContinue |
                                ForEach-Object { $candidates.Add($_.FullName) }
                        }
                    }
                }
            }
        }
    }

    # Direct glob fallback in case vswhere is absent or in a non-standard location
    foreach ($pf in @($env:ProgramFiles, ${env:ProgramFiles(x86)})) {
        if ([string]::IsNullOrWhiteSpace($pf)) { continue }
        $vsRoot = Join-Path $pf "Microsoft Visual Studio"
        if (Test-Path $vsRoot) {
            Get-ChildItem (Join-Path $vsRoot "*\*\VC\Redist\MSVC\*\$TargetArch\Microsoft.VC*.CRT") -Directory -ErrorAction SilentlyContinue |
                Sort-Object FullName -Descending |
                ForEach-Object { $candidates.Add($_.FullName) }
        }
    }

    # Also check System32 as fallback ONLY when host CRT DLLs actually match $ExpectedMachine
    $candidates.Add((Join-Path $env:WINDIR "System32"))

    foreach ($dir in $candidates) {
        $probe = Join-Path $dir "msvcp140.dll"
        if (Test-Path $probe) {
            try {
                if ((Get-PeMachine $probe) -eq $ExpectedMachine) {
                    return $dir
                }
            } catch {
                continue
            }
        }
    }
    return $null
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$resolvedBin = (Resolve-Path $BinaryPath).Path

$expectedMachine = if ($Arch -eq "x64") { [uint16]0x8664 } else { [uint16]0xAA64 }
$expectedLabel = if ($Arch -eq "x64") { "AMD64 (x64)" } else { "ARM64 (aarch64)" }

$actualMachine = Get-PeMachine $resolvedBin
if ($actualMachine -ne $expectedMachine) {
    throw ("Architecture mismatch for {0}: expected 0x{1:X4} ({2}), got 0x{3:X4}" -f $resolvedBin, $expectedMachine, $expectedLabel, $actualMachine)
}
Write-Host ("Verified PE architecture: {0} -> 0x{1:X4} ({2})" -f $resolvedBin, $actualMachine, $expectedLabel)

$cleanVersion = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
$folderName = "Phantom-$cleanVersion-windows-$Arch"
$zipName = "$folderName-portable.zip"

$outAbs = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repoRoot $OutDir }
$stageParent = Join-Path $outAbs "_stage_$Arch"
$stageDir = Join-Path $stageParent $folderName
$zipPath = Join-Path $outAbs $zipName

if (Test-Path $stageParent) { Remove-Item $stageParent -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $stageDir "models") -Force | Out-Null

# 1. Copy compiled standalone executable
Copy-Item $resolvedBin (Join-Path $stageDir "phantom.exe") -Force

# 2. Bundle app-local MSVC CRT DLLs matching the target architecture
$crtDir = Find-MatchingCrtDir -TargetArch $Arch -ExpectedMachine $expectedMachine
if (-not $crtDir) {
    throw "Could not find matching $expectedLabel MSVC CRT redistributable DLLs (msvcp140.dll)."
}
Write-Host "Bundling matching $expectedLabel CRT DLLs from: $crtDir"

$crtDlls = @(
    "msvcp140.dll",
    "msvcp140_1.dll",
    "msvcp140_2.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "concrt140.dll"
)
$copiedDlls = 0
foreach ($dll in $crtDlls) {
    $src = Join-Path $crtDir $dll
    if (Test-Path $src) {
        $info = Get-Item $src
        if ($info.Length -gt 0 -and (Get-PeMachine $src) -eq $expectedMachine) {
            Copy-Item $src (Join-Path $stageDir $dll) -Force
            $copiedDlls++
        }
    }
}
if (-not (Test-Path (Join-Path $stageDir "msvcp140.dll"))) {
    throw "Required msvcp140.dll failed to copy into portable bundle."
}
Write-Host "Bundled $copiedDlls verified $expectedLabel CRT DLL(s)."

# Safety check: never ship a stub DirectML.dll (Windows 11 provides System32\DirectML.dll)
$badDml = Join-Path $stageDir "DirectML.dll"
if (Test-Path $badDml) { Remove-Item $badDml -Force }

# 3. Copy starter runtime files and documentation
foreach ($f in @("rules.md", "playbook.md", ".env.example", "LICENSE")) {
    $src = Join-Path $repoRoot $f
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $stageDir $f) -Force
    }
}

$portableReadme = @"
PHANTOM $cleanVersion - Windows $expectedLabel Portable Edition
================================================================

100% portable, no installer required. All settings, logs, memory, and device specs
are stored right inside this folder next to phantom.exe.

QUICK START (30 SECONDS)
------------------------
1. Extract the ENTIRE folder anywhere on your PC (do not run directly from inside the zip).
2. Double-click phantom.exe.
3. Click the Settings gear icon in the top-right bar and enter:
   - API Base URL (any OpenAI-compatible vision endpoint: OpenRouter, OpenAI, Groq, local vLLM/Ollama, etc.)
   - API Key
   - Vision Model ID (plus optional stronger Planner Model)
4. Click Save (this creates a local .env file inside this folder).
5. Type any goal and click Run Goal.

SAFETY CONTROLS
---------------
- Press Esc at any time to immediately abort mouse/keyboard motion, drags, commands, and API calls.
- Move the mouse to the top-left corner (0, 0) to trigger the built-in FAILSAFE abort.
- To control elevated Administrator windows (like Task Manager), click the "Run as Admin"
  button in Phantom's title bar.

VISION LAYERS
-------------
- Layer 1 (Win32 UIA + Taskbar) and Layer 2 (Windows 11 Native WinRT OCR) work offline
  out of the box with zero extra downloads.
- Optional Layer 3 (Microsoft OmniParser v2.0 Icon Detector): see models\README.txt.

PROJECT & SOURCE CODE
---------------------
https://github.com/Aboodseada1/Phantom
"@
[System.IO.File]::WriteAllText((Join-Path $stageDir "PORTABLE_README.txt"), $portableReadme, [System.Text.UTF8Encoding]::new($false))

$modelsReadme = @"
Optional Layer 3 Vision: Microsoft OmniParser v2.0 Icon Detector
================================================================

Phantom already runs Layer 1 (Win32 UIA + Taskbar) and Layer 2 (Windows 11 WinRT OCR)
completely offline with zero extra files.

To enable optional Layer 3 (unnamed icon bounding boxes for custom-drawn apps like
Photoshop, After Effects, FL Studio, and Blender):

1. Obtain or export the Microsoft OmniParser v2.0 icon_detect ONNX model
   (see https://huggingface.co/microsoft/OmniParser-v2.0).
2. Place the file in this folder named exactly:
   omniparser_v2_icon_detect.onnx
3. Restart Phantom. The top badge will automatically switch to "3-Layer Vision Ready".
"@
[System.IO.File]::WriteAllText((Join-Path $stageDir "models\README.txt"), $modelsReadme, [System.Text.UTF8Encoding]::new($false))

# 4. Create clean portable zip with top-level folder and POSIX forward-slash entry paths
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zipStream = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::Create)
$outArchive = New-Object System.IO.Compression.ZipArchive($zipStream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
try {
    $allFiles = Get-ChildItem -Path $stageDir -Recurse -File
    foreach ($file in $allFiles) {
        $rel = $file.FullName.Substring($stageDir.Length).TrimStart('\', '/').Replace('\', '/')
        $entryName = "$folderName/$rel"
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $outArchive,
            $file.FullName,
            $entryName,
            [System.IO.Compression.CompressionLevel]::Optimal
        ) | Out-Null
    }
} finally {
    $outArchive.Dispose()
    $zipStream.Dispose()
}

# 5. Verify zip archive opens cleanly and contains phantom.exe + msvcp140.dll
$archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    $entries = @($archive.Entries | ForEach-Object { $_.FullName.Replace('\', '/') })
    if (-not ($entries -contains "$folderName/phantom.exe")) {
        throw "Zip verification failed: missing $folderName/phantom.exe"
    }
    if (-not ($entries -contains "$folderName/msvcp140.dll")) {
        throw "Zip verification failed: missing $folderName/msvcp140.dll"
    }
    Write-Host ("Verified zip contents ({0} files): {1}" -f $entries.Count, $zipPath)
} finally {
    $archive.Dispose()
}

$hash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$sizeMb = [Math]::Round((Get-Item $zipPath).Length / 1MB, 2)
Write-Host ("READY: {0} ({1} MB) | SHA256: {2}" -f $zipName, $sizeMb, $hash)

Remove-Item $stageParent -Recurse -Force
