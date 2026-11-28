#Requires -Version 5.1
<#
.SYNOPSIS
    One-command build, install, and launch for WinControl.
.DESCRIPTION
    Builds WinControl in release mode, copies the binary to a permanent
    location, registers it to run at Windows startup, and launches it.
.EXAMPLE
    .\install.ps1
#>

$ErrorActionPreference = "Stop"

# ── Paths ──────────────────────────────────────────────────────────────────────
$InstallDir  = Join-Path $env:LOCALAPPDATA "WinControl"
$ExeName     = "WinControl.exe"
$InstallPath = Join-Path $InstallDir $ExeName

# ── Banner ─────────────────────────────────────────────────────────────────────
Write-Host ""
Write-Host "  ██╗    ██╗██╗███╗   ██╗ ██████╗ ██████╗ ███╗   ██╗████████╗██████╗  ██████╗ ██╗     " -ForegroundColor Cyan
Write-Host "  ██║    ██║██║████╗  ██║██╔════╝██╔═══██╗████╗  ██║╚══██╔══╝██╔══██╗██╔═══██╗██║     " -ForegroundColor Cyan
Write-Host "  ██║ █╗ ██║██║██╔██╗ ██║██║     ██║   ██║██╔██╗ ██║   ██║   ██████╔╝██║   ██║██║     " -ForegroundColor Cyan
Write-Host "  ██║███╗██║██║██║╚██╗██║██║     ██║   ██║██║╚██╗██║   ██║   ██╔══██╗██║   ██║██║     " -ForegroundColor Cyan
Write-Host "  ╚███╔███╔╝██║██║ ╚████║╚██████╗╚██████╔╝██║ ╚████║   ██║   ██║  ██║╚██████╔╝███████╗" -ForegroundColor Cyan
Write-Host "   ╚══╝╚══╝ ╚═╝╚═╝  ╚═══╝ ╚═════╝ ╚═════╝ ╚═╝  ╚═══╝   ╚═╝   ╚═╝  ╚═╝ ╚═════╝ ╚══════╝" -ForegroundColor Cyan
Write-Host ""
Write-Host "  Snap Layouts for Windows 10  •  Install Script" -ForegroundColor White
Write-Host ""

# ── 1. Build ───────────────────────────────────────────────────────────────────
Write-Host "[ 1/4 ]  Building release binary..." -ForegroundColor Yellow
cargo build --release
if ($LASTEXITCODE -ne 0) {
    Write-Host "  ✗ Build failed. See errors above." -ForegroundColor Red
    exit 1
}
Write-Host "  ✓ Build succeeded." -ForegroundColor Green
Write-Host ""

# ── 2. Copy binary ─────────────────────────────────────────────────────────────
Write-Host "[ 2/4 ]  Installing to $InstallDir..." -ForegroundColor Yellow
if (-not (Test-Path $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir | Out-Null
}
$BuiltExe = Join-Path $PSScriptRoot "target\release\wincontrol.exe"
Copy-Item -Path $BuiltExe -Destination $InstallPath -Force
Write-Host "  ✓ Copied binary → $InstallPath" -ForegroundColor Green
Write-Host ""

# ── 3. Register startup ────────────────────────────────────────────────────────
Write-Host "[ 3/4 ]  Registering startup entry..." -ForegroundColor Yellow
& $InstallPath --install
Write-Host ""

# ── 4. Launch ─────────────────────────────────────────────────────────────────
Write-Host "[ 4/4 ]  Launching WinControl..." -ForegroundColor Yellow
Start-Process -FilePath $InstallPath
Write-Host "  ✓ WinControl is running in the system tray." -ForegroundColor Green
Write-Host ""
Write-Host "  Done! Right-click the tray icon to configure." -ForegroundColor White
Write-Host "  To uninstall, run: .\uninstall.ps1" -ForegroundColor DarkGray
Write-Host ""
