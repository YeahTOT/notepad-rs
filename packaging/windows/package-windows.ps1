<#
.SYNOPSIS
  Build Windows portable ZIP and Inno Setup installer (.exe) for NotepadRS.
.EXAMPLE
  .\packaging\windows\package-windows.ps1 -Version 0.1.0 -Arch x64
#>
param(
    [string]$Version = "0.1.0",
    [string]$Arch = "x64",
    [string]$BinPath = "",
    [string]$OutDir = "",
    [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"
$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$CleanVersion = $Version.TrimStart("v")

if ([string]::IsNullOrWhiteSpace($BinPath)) {
    $BinPath = Join-Path $RootDir "target\release\notepad-rs.exe"
}
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $RootDir "dist"
}

if (-not (Test-Path $BinPath)) {
    throw "Release binary not found at $BinPath. Build it first with: cargo build --release --bin notepad-rs"
}
$BinPath = (Resolve-Path $BinPath).Path

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path

# 1. Create Portable ZIP bundle
$StageName = "notepad-rs-$CleanVersion-windows-$Arch-portable"
$StageDir = Join-Path $OutDir $StageName
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "plugins\examples") | Out-Null

Copy-Item $BinPath (Join-Path $StageDir "notepad-rs.exe")
Copy-Item (Join-Path $RootDir "plugins\examples\*.lua") (Join-Path $StageDir "plugins\examples\")
Copy-Item (Join-Path $RootDir "LICENSE") $StageDir
Copy-Item (Join-Path $RootDir "README.md") $StageDir
Copy-Item (Join-Path $RootDir "README_EN.md") $StageDir

$ZipPath = Join-Path $OutDir "$StageName.zip"
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal
Remove-Item -Recurse -Force $StageDir
Write-Host "Built portable ZIP: $ZipPath"

# 2. Build Inno Setup Installer (.exe) on x64 when ISCC is available
if (-not $SkipInstaller -and $Arch -eq "x64") {
    $IconPath = Join-Path $OutDir "notepad-rs.ico"
    python (Join-Path $RootDir "packaging\generate_icon.py") --ico $IconPath
    if ($LASTEXITCODE -ne 0) { throw "Icon generation failed with exit code $LASTEXITCODE" }

    $Iscc = Get-Command iscc -ErrorAction SilentlyContinue
    if (-not $Iscc) {
        $DefaultIscc = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
        if (Test-Path $DefaultIscc) {
            $Iscc = Get-Command $DefaultIscc
        }
    }

    if ($Iscc) {
        $IssPath = Join-Path $RootDir "packaging\windows\notepad-rs.iss"
        & $Iscc.Source `
            "/DMyAppVersion=$CleanVersion" `
            "/DBinPath=$BinPath" `
            "/DIconPath=$IconPath" `
            "/DOutDir=$OutDir" `
            $IssPath
        if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
        Remove-Item -Force $IconPath -ErrorAction SilentlyContinue
        Write-Host "Built Inno Setup installer in $OutDir"
    } else {
        Write-Warning "Inno Setup (iscc) not found; skipped .exe installer generation."
    }
}
