#Requires -Version 5.1
<#
.SYNOPSIS
    Fully uninstalls WinControl from this machine.
.DESCRIPTION
    Stops any running WinControl process, removes the startup registry entry,
    deletes the installed binary and all app data.
.EXAMPLE
    .\uninstall.ps1
#>

$ErrorActionPreference = "SilentlyContinue"

$InstallDir  = Join-Path $env:LOCALAPPDATA "WinControl"
$ExeName     = "WinControl.exe"
$InstallPath = Join-Path $InstallDir $ExeName

Write-Host ""
Write-Host "  WinControl — Uninstaller" -ForegroundColor Cyan
Write-Host ""

# ── 1. Stop running instance ───────────────────────────────────────────────────
Write-Host "[ 1/4 ]  Stopping WinControl process..." -ForegroundColor Yellow
$procs = Get-Process -Name "wincontrol" -ErrorAction SilentlyContinue
if ($procs) {
    $procs | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Write-Host "  ✓ Process stopped." -ForegroundColor Green
} else {
    Write-Host "  (No running process found)" -ForegroundColor DarkGray
}
Write-Host ""

# ── 2. Remove startup entry & app data via CLI ─────────────────────────────────
Write-Host "[ 2/4 ]  Removing startup entry and app data..." -ForegroundColor Yellow
if (Test-Path $InstallPath) {
    & $InstallPath --uninstall
} else {
    # Try dev build as fallback
    $DevBuild = Join-Path $PSScriptRoot "target\release\wincontrol.exe"
    if (Test-Path $DevBuild) {
        & $DevBuild --uninstall
    } else {
        # Manual removal of registry key if no binary is available
        Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
                            -Name "WinControl" -ErrorAction SilentlyContinue
        Write-Host "  ✓ Removed startup registry entry (manual)." -ForegroundColor Green

        $DataDir = Join-Path $env:APPDATA "WinControl"
        if (Test-Path $DataDir) {
            Remove-Item -Recurse -Force $DataDir
            Write-Host "  ✓ Removed app data: $DataDir" -ForegroundColor Green
        }
    }
}
Write-Host ""

# ── 3. Remove installed binary & folder ────────────────────────────────────────
Write-Host "[ 3/4 ]  Removing installed files..." -ForegroundColor Yellow
if (Test-Path $InstallDir) {
    Remove-Item -Recurse -Force $InstallDir -ErrorAction SilentlyContinue
    Write-Host "  ✓ Removed install directory: $InstallDir" -ForegroundColor Green
} else {
    Write-Host "  (Install directory not found — skipping)" -ForegroundColor DarkGray
}
Write-Host ""

# ── 4. Done ────────────────────────────────────────────────────────────────────
Write-Host "[ 4/4 ]  Cleanup complete." -ForegroundColor Yellow
Write-Host ""
Write-Host "  WinControl has been fully uninstalled." -ForegroundColor White
Write-Host "  You can delete this project folder manually if desired." -ForegroundColor DarkGray
Write-Host ""
