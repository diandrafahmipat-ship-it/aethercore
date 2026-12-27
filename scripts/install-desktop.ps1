<#
.SYNOPSIS
    AetherCore Windows Start Menu & Windows Search Installer.
.DESCRIPTION
    Builds and installs AetherCore into %LOCALAPPDATA%\Programs\AetherCore, creates
    Start Menu and Desktop shortcuts so AetherCore appears instantly in Windows Search,
    and registers App Paths so Win+R -> "aethercore" launches directly without a terminal.
.PARAMETER SkipBuild
    Skip cargo/vite release build and reuse existing target\release\aethercore.exe.
.PARAMETER Autostart
    Also register AetherCore to launch automatically when signing into Windows (24/7 hosting).
.PARAMETER Uninstall
    Remove installed binary, Start Menu/Desktop shortcuts, and registry entries.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$Autostart,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\AetherCore"
$TargetExe = Join-Path $InstallDir "AetherCore.exe"
$TargetIcon = Join-Path $InstallDir "AetherCore.ico"
$StartMenuShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\AetherCore.lnk"
$DesktopShortcut = Join-Path ([Environment]::GetFolderPath("Desktop")) "AetherCore.lnk"
$AppPathReg = "HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\aethercore.exe"
$RunReg = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"

if ($Uninstall) {
    Write-Host "[AetherCore] Removing Windows Start Menu & Desktop integration..."
    foreach ($p in @($StartMenuShortcut, $DesktopShortcut)) {
        if (Test-Path $p) { Remove-Item -Force $p }
    }
    if (Test-Path $InstallDir) { Remove-Item -Recurse -Force $InstallDir }
    if (Test-Path $AppPathReg) { Remove-Item -Recurse -Force $AppPathReg }
    if (Get-ItemProperty -Path $RunReg -Name "AetherCore" -ErrorAction SilentlyContinue) {
        Remove-ItemProperty -Path $RunReg -Name "AetherCore" -ErrorAction SilentlyContinue
    }
    Write-Host "[AetherCore] Uninstalled cleanly."
    exit 0
}

$ReleaseExe = Join-Path $ProjectRoot "src-tauri\target\release\aethercore.exe"

if (-not $SkipBuild -or -not (Test-Path $ReleaseExe)) {
    Write-Host "[AetherCore] Building frontend & native Windows release binary..."
    Push-Location $ProjectRoot
    try {
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "Frontend build failed" }
    } finally { Pop-Location }

    Push-Location (Join-Path $ProjectRoot "src-tauri")
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw "Rust release build failed" }
    } finally { Pop-Location }
}

if (-not (Test-Path $ReleaseExe)) {
    throw "Release binary not found at $ReleaseExe"
}

Write-Host "[AetherCore] Installing binary to $InstallDir..."
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Force $ReleaseExe $TargetExe
Copy-Item -Force (Join-Path $ProjectRoot "src-tauri\icons\icon.ico") $TargetIcon

Write-Host "[AetherCore] Creating Start Menu & Desktop shortcuts (indexed by Windows Search)..."
$WshShell = New-Object -ComObject WScript.Shell

foreach ($ShortcutPath in @($StartMenuShortcut, $DesktopShortcut)) {
    $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $TargetExe
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.IconLocation = "$TargetIcon,0"
    $Shortcut.Description = "AetherCore — 24/7 Cross-Play Minecraft Universal Server Studio"
    $Shortcut.Save()
}

# Register App Path so Win+R -> "aethercore" works directly
New-Item -Path $AppPathReg -Force | Out-Null
Set-ItemProperty -Path $AppPathReg -Name "(Default)" -Value $TargetExe
Set-ItemProperty -Path $AppPathReg -Name "Path" -Value $InstallDir

if ($Autostart) {
    Write-Host "[AetherCore] Registering Windows login autostart..."
    Set-ItemProperty -Path $RunReg -Name "AetherCore" -Value "`"$TargetExe`""
}

Write-Host ""
Write-Host "AetherCore installed cleanly!" -ForegroundColor Green
Write-Host "Tekan tombol Windows lalu ketik 'AetherCore' atau 'Minecraft' di Windows Search untuk membuka langsung tanpa terminal."
