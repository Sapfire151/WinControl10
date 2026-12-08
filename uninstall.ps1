<#
.SYNOPSIS
    Fully uninstalls WinControl from this machine.
.DESCRIPTION
    Stops any running WinControl process, removes the startup registry entry,
    deletes the installed binary and all app data.
.EXAMPLE
    irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/uninstall.ps1 | iex
#>

$ErrorActionPreference = "SilentlyContinue"

$InstallDir  = Join-Path $env:LOCALAPPDATA "WinControl"
$ExeName     = "WinControl.exe"
$InstallPath = Join-Path $InstallDir $ExeName

Write-Host ""
Write-Host "  WinControl: Uninstaller" -ForegroundColor Cyan
Write-Host ""

# -- 1. Stop running instance
Write-Host "[ 1/4 ]  Stopping WinControl process..." -ForegroundColor Yellow
$procs = Get-Process -Name "wincontrol" -ErrorAction SilentlyContinue
if ($procs) {
    $procs | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Write-Host "  OK  Process stopped." -ForegroundColor Green
} else {
    Write-Host "  (No running process found)" -ForegroundColor DarkGray
}
Write-Host ""

# -- 2. Remove startup entry & app data via CLI
Write-Host "[ 2/4 ]  Removing startup entry and app data..." -ForegroundColor Yellow
if (Test-Path $InstallPath) {
    & $InstallPath --uninstall
} else {
    # Try dev build as fallback ($PSScriptRoot is empty when piped through iex)
    $DevBuild = if ($PSScriptRoot) { Join-Path $PSScriptRoot "target\release\wincontrol.exe" }
    if ($DevBuild -and (Test-Path $DevBuild)) {
        & $DevBuild --uninstall
    } else {
        # Manual removal of registry key if no binary is available
        Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
                            -Name "WinControl" -ErrorAction SilentlyContinue
        Write-Host "  OK  Removed startup registry entry (manual)." -ForegroundColor Green

        $DataDir = Join-Path $env:APPDATA "WinControl"
        $CfgPath = Join-Path $DataDir "config.json"
        if ((Test-Path $CfgPath) -and (Get-Content $CfgPath -Raw | ConvertFrom-Json).windows_snap_turned_off) {
            Set-ItemProperty -Path "HKCU:\Control Panel\Desktop" -Name "WindowArrangementActive" -Value "1"
            Write-Host "  OK  Turned Windows' built-in snap back on (applies after sign-out)." -ForegroundColor Green
        }
        if (Test-Path $DataDir) {
            Remove-Item -Recurse -Force $DataDir
            Write-Host "  OK  Removed app data: $DataDir" -ForegroundColor Green
        }
    }
}
Write-Host ""

# -- 3. Remove installed binary & folder
Write-Host "[ 3/4 ]  Removing installed files..." -ForegroundColor Yellow
if (Test-Path $InstallDir) {
    Remove-Item -Recurse -Force $InstallDir -ErrorAction SilentlyContinue
    Write-Host "  OK  Removed install directory: $InstallDir" -ForegroundColor Green
} else {
    Write-Host "  (Install directory not found: skipping)" -ForegroundColor DarkGray
}
Write-Host ""

# -- 4. Done
Write-Host "[ 4/4 ]  Cleanup complete." -ForegroundColor Yellow
Write-Host ""
Write-Host "  WinControl has been fully uninstalled." -ForegroundColor White
Write-Host ""
