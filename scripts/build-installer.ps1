param(
    [switch]$SkipBuild,
    [switch]$InstallInnoSetup,
    [switch]$PortableZip,
    [string]$Version
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$CargoToml = Join-Path $RepoRoot "Cargo.toml"
$ReleaseDir = Join-Path $RepoRoot "target\release"
$IssPath = Join-Path $RepoRoot "installer\derianlokotty.iss"
$DistDir = Join-Path $RepoRoot "dist"

if (-not $Version) {
    $verLine = Select-String -Path $CargoToml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if ($verLine) {
        $Version = $verLine.Matches[0].Groups[1].Value
    } else {
        $Version = "0.1.0"
    }
}

Write-Host "==> derianlokotty installer builder (v$Version)" -ForegroundColor Cyan

# 1. Build release binaries unless -SkipBuild is passed
if (-not $SkipBuild) {
    Write-Host "==> Building release binaries..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    try {
        cargo build --release --offline
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed (exit code $LASTEXITCODE)"
        }
    } finally {
        Pop-Location
    }
}

foreach ($bin in @("derianlokotty.exe", "lokote.exe")) {
    $p = Join-Path $ReleaseDir $bin
    if (-not (Test-Path $p)) {
        throw "Missing release binary: $p (run without -SkipBuild)"
    }
}

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

# Optional portable zip bundle
if ($PortableZip) {
    $zipPath = Join-Path $DistDir "derianlokotty-$Version-win64-portable.zip"
    $files = @(
        (Join-Path $ReleaseDir "derianlokotty.exe"),
        (Join-Path $ReleaseDir "lokote.exe"),
        (Join-Path $RepoRoot "README.md")
    )
    foreach ($opt in @("conpty.dll", "OpenConsole.exe")) {
        $optPath = Join-Path $ReleaseDir $opt
        if (Test-Path $optPath) { $files += $optPath }
    }
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path $files -DestinationPath $zipPath
    Write-Host "==> Created portable zip: $zipPath" -ForegroundColor Green
}

# 2. Locate Inno Setup 6 compiler (ISCC.exe)
function Find-Iscc {
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $candidates = @(
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { return $c }
    }
    return $null
}

$iscc = Find-Iscc

if (-not $iscc -and $InstallInnoSetup) {
    Write-Host "==> Installing Inno Setup 6 via winget..." -ForegroundColor Cyan
    winget install --id JRSoftware.InnoSetup -e --accept-source-agreements --accept-package-agreements
    if ($LASTEXITCODE -ne 0) {
        throw "winget failed to install Inno Setup 6 (exit code $LASTEXITCODE)"
    }
    $iscc = Find-Iscc
}

if (-not $iscc) {
    Write-Host ""
    Write-Warning "Inno Setup 6 (ISCC.exe) was not found."
    Write-Host "Install it once with:" -ForegroundColor Yellow
    Write-Host "  winget install --id JRSoftware.InnoSetup -e"
    Write-Host "Or re-run this script with:" -ForegroundColor Yellow
    Write-Host "  .\scripts\build-installer.ps1 -InstallInnoSetup -SkipBuild"
    Write-Host "Or build a portable zip right now with:" -ForegroundColor Yellow
    Write-Host "  .\scripts\build-installer.ps1 -PortableZip -SkipBuild"
    exit 1
}

# 3. Compile Setup Wizard executable
Write-Host "==> Compiling installer with: $iscc" -ForegroundColor Cyan
& $iscc `
    "/DAppVersion=$Version" `
    "/DReleaseDir=$ReleaseDir" `
    "/DOutputDir=$DistDir" `
    $IssPath

if ($LASTEXITCODE -ne 0) {
    throw "ISCC failed with exit code $LASTEXITCODE"
}

$setupExe = Join-Path $DistDir "derianlokotty-setup-$Version-x64.exe"
if (Test-Path $setupExe) {
    $mb = [math]::Round((Get-Item $setupExe).Length / 1MB, 2)
    Write-Host "==> Built Setup Wizard: $setupExe ($mb MB)" -ForegroundColor Green
} else {
    Write-Host "==> Installer built in: $DistDir" -ForegroundColor Green
}
