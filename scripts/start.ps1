[CmdletBinding()]
param(
    [int]$Port = 9470,
    [switch]$NoElevate,
    [switch]$NoOpen,
    [switch]$Rebuild,
    [switch]$InstallStartup,
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host "Sentinel Task Manager - One-Command Windows Launcher" -ForegroundColor Cyan
    Write-Host "  .\start.bat                 Build if needed, set Firewall/Admin, run & open browser"
    Write-Host "  .\start.bat -Port 9480      Run on a custom port"
    Write-Host "  .\start.bat -InstallStartup Also register auto-start at Windows logon"
    Write-Host "  .\start.bat -Rebuild        Force rebuild frontend + Rust release binary"
    Write-Host "  .\start.bat -NoElevate      Run in Standard mode without UAC prompt"
    Write-Host "  .\start.bat -NoOpen         Do not auto-open the browser"
    exit 0
}

$RootDir = Split-Path -Parent $PSScriptRoot
$BackendDir = Join-Path $RootDir "backend-rust"
$StaticDir = Join-Path $BackendDir "static-web"
$DataDir = Join-Path $BackendDir "data"
$ExePath = Join-Path $BackendDir "target\release\sentinel-taskmgr.exe"
$HealthUrl = "http://127.0.0.1:$Port/api/v1/health/readiness"

function Show-AccessUrls([int]$ListenPort) {
    Write-Host ""
    Write-Host "Open Sentinel Task Manager:" -ForegroundColor Cyan
    Write-Host "  This PC   : http://127.0.0.1:$ListenPort"
    $LanIps = Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue |
        Where-Object { $_.IPAddress -ne "127.0.0.1" -and $_.IPAddress -notlike "169.254.*" -and $_.PrefixOrigin -ne "WellKnown" } |
        Select-Object -ExpandProperty IPAddress -Unique
    foreach ($Ip in $LanIps) {
        Write-Host "  LAN / VPN : http://${Ip}:$ListenPort"
    }
    if (Get-Command tailscale -ErrorAction SilentlyContinue) {
        $TsIp = & tailscale ip -4 2>$null
        if ($LASTEXITCODE -eq 0 -and $TsIp) {
            Write-Host "  Tailscale : http://${TsIp}:$ListenPort  (HTTPS: tailscale serve --bg $ListenPort)"
        }
    }
    Write-Host ""
}

function Test-SentinelHealth([string]$Url) {
    try {
        $res = Invoke-RestMethod -Uri $Url -TimeoutSec 2
        return ($res.service -eq "sentinel-taskmgr")
    }
    catch {
        return $false
    }
}

$Identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$Principal = New-Object Security.Principal.WindowsPrincipal($Identity)
$IsAdmin = $Principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

# Check if already running BEFORE prompting for UAC elevation
$ExistingListener = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue
if ($ExistingListener) {
    if (Test-SentinelHealth -Url $HealthUrl) {
        Write-Host "[OK] Sentinel Task Manager is already running on port $Port." -ForegroundColor Green
        Show-AccessUrls -ListenPort $Port
        if (-not $NoOpen) { Start-Process "http://127.0.0.1:$Port" }
        exit 0
    }
    Write-Host "[ERR] Port $Port is already used by another program. Try: .\start.bat -Port 9480" -ForegroundColor Red
    exit 1
}

# Request Administrator privileges so Firewall rule & elevated controls work automatically
if (-not $IsAdmin -and -not $NoElevate) {
    Write-Host "Requesting Administrator permission for Firewall (TCP $Port) and full Task Manager controls..." -ForegroundColor Yellow
    $ArgList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-Port", "$Port", "-NoElevate")
    if ($NoOpen) { $ArgList += "-NoOpen" }
    if ($Rebuild) { $ArgList += "-Rebuild" }
    if ($InstallStartup) { $ArgList += "-InstallStartup" }
    try {
        Start-Process -FilePath "powershell.exe" -Verb RunAs -ArgumentList $ArgList
        exit 0
    }
    catch {
        Write-Host "[INFO] UAC cancelled - continuing in Standard mode (some system actions require Admin)." -ForegroundColor Yellow
    }
}

# Idempotent Windows Firewall rule when elevated
if ($IsAdmin) {
    $RuleName = "Sentinel Task Manager (TCP $Port)"
    $ExistingRule = Get-NetFirewallRule -DisplayName $RuleName -ErrorAction SilentlyContinue
    if ($ExistingRule) {
        Set-NetFirewallRule -DisplayName $RuleName -Enabled True -Profile Private -Direction Inbound -Action Allow | Out-Null
    }
    else {
        New-NetFirewallRule `
            -DisplayName $RuleName `
            -Direction Inbound `
            -LocalPort $Port `
            -Protocol TCP `
            -Profile Private `
            -Action Allow `
            -Description "Allow LAN / Tailscale access to Sentinel Task Manager" | Out-Null
    }
    Write-Host "[OK] Windows Firewall ready for Private LAN / Tailscale (TCP $Port)." -ForegroundColor Green
}

# Auto-build unified binary on first run or when -Rebuild is passed
$NeedsBuild = $Rebuild -or (-not (Test-Path $ExePath)) -or (-not (Test-Path (Join-Path $StaticDir "index.html")))
if ($NeedsBuild) {
    $Missing = @()
    if (-not (Get-Command node -ErrorAction SilentlyContinue)) { $Missing += "Node.js 22+ (https://nodejs.org)" }
    if (-not (Get-Command npm -ErrorAction SilentlyContinue)) { $Missing += "npm (bundled with Node.js)" }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $Missing += "Rust / cargo (https://rustup.rs)" }
    if ($Missing.Count -gt 0) {
        Write-Host "[ERR] First-time build needs these tools installed:" -ForegroundColor Red
        foreach ($Tool in $Missing) { Write-Host "  - $Tool" }
        exit 1
    }
    Write-Host "First-time setup: building Sentinel Task Manager..." -ForegroundColor Cyan
    & (Join-Path $PSScriptRoot "build-release.ps1")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if ($InstallStartup) {
    & (Join-Path $PSScriptRoot "setup-windows-host.ps1") -Port $Port -InstallStartupTask -RunElevated:$IsAdmin
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

Show-AccessUrls -ListenPort $Port
Write-Host "Starting server (press Ctrl+C to stop)..." -ForegroundColor Green

$OpenJob = $null
if (-not $NoOpen) {
    $OpenJob = Start-Job -ScriptBlock {
        param($CheckUrl, $AppUrl)
        for ($i = 0; $i -lt 40; $i++) {
            Start-Sleep -Milliseconds 300
            try {
                $null = Invoke-RestMethod -Uri $CheckUrl -TimeoutSec 2
                Start-Process $AppUrl
                break
            }
            catch {}
        }
    } -ArgumentList $HealthUrl, "http://127.0.0.1:$Port"
}

$ExitCode = 0
try {
    & $ExePath --bind "0.0.0.0:$Port" --data-dir $DataDir --static-dir $StaticDir
    $ExitCode = $LASTEXITCODE
}
finally {
    if ($OpenJob) {
        Stop-Job $OpenJob -ErrorAction SilentlyContinue | Out-Null
        Remove-Job $OpenJob -Force -ErrorAction SilentlyContinue | Out-Null
    }
}

if ($ExitCode -ne 0) {
    Write-Host ""
    Write-Host "[ERR] Sentinel exited with code $ExitCode." -ForegroundColor Red
    if ($Host.Name -eq "ConsoleHost" -and [Environment]::UserInteractive) {
        Read-Host "Press Enter to close" | Out-Null
    }
    exit $ExitCode
}
