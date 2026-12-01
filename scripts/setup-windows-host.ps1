[CmdletBinding()]
param(
    [int]$Port = 9470,
    [switch]$InstallStartupTask,
    [switch]$RunElevated,
    [string]$AgentConnect = "",
    [string]$AgentToken = "",
    [string]$AgentName = $env:COMPUTERNAME
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$BackendDir = Join-Path $RootDir "backend-rust"
$ReleaseExe = Join-Path $BackendDir "target\release\sentinel-taskmgr.exe"
$DebugExe = Join-Path $BackendDir "target\debug\sentinel-taskmgr.exe"
$ExePath = if (Test-Path $ReleaseExe) { $ReleaseExe } else { $DebugExe }

$OsInfo = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
$OsCaption = if ($OsInfo) { $OsInfo.Caption } else { "Microsoft Windows" }
$OsBuild = if ($OsInfo) { [int]$OsInfo.BuildNumber } else { 0 }
$SupportsEcoQos = if ($OsCaption -like "*Server*") { $OsBuild -ge 20348 } else { $OsBuild -ge 16299 -or $OsBuild -eq 0 }

$Identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$Principal = New-Object Security.Principal.WindowsPrincipal($Identity)
$IsAdmin = $Principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

Write-Host "=== Sentinel Task Manager — Windows 10/11 & Server Self-Host Setup ===" -ForegroundColor Cyan
Write-Host "Detected OS            : $OsCaption (Build $OsBuild)"
Write-Host "Efficiency Control     : $(if ($SupportsEcoQos) { 'Native Win32 EcoQoS' } else { 'Low Priority Fallback (<Build 16299 / Server 2019)' })"
Write-Host "Elevated Administrator : $IsAdmin"
Write-Host "Target Binary          : $ExePath"
Write-Host ""

$IsReverseAgent = -not [string]::IsNullOrWhiteSpace($AgentConnect)

if (-not $IsReverseAgent) {
    # 1. Windows Firewall rule for LAN & Tailscale access (Hub / Direct mode)
    $RuleName = "Sentinel Task Manager (TCP $Port)"
    if ($IsAdmin) {
        $ExistingRule = Get-NetFirewallRule -DisplayName $RuleName -ErrorAction SilentlyContinue
        if ($ExistingRule) {
            Set-NetFirewallRule -DisplayName $RuleName -Enabled True -Profile Private -Direction Inbound -Action Allow
        }
        else {
            New-NetFirewallRule `
                -DisplayName $RuleName `
                -Direction Inbound `
                -LocalPort $Port `
                -Protocol TCP `
                -Profile Private `
                -Action Allow `
                -Description "Allow LAN / Tailscale HTTP+WebSocket access to Sentinel Task Manager" | Out-Null
        }
        Write-Host "[OK] Windows Firewall rule enabled for Private profile (TCP $Port)." -ForegroundColor Green
    }
    else {
        Write-Host "[INFO] Non-admin PowerShell detected. Run in Elevated PowerShell to open Firewall:" -ForegroundColor Yellow
        Write-Host "  New-NetFirewallRule -DisplayName '$RuleName' -Direction Inbound -LocalPort $Port -Protocol TCP -Profile Private -Action Allow"
    }

    Write-Host ""

    # 2. Detect local Wi-Fi / LAN IPs
    $LanIps = Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue |
        Where-Object { $_.IPAddress -notlike "127.*" -and $_.IPAddress -notlike "169.254.*" } |
        Select-Object -ExpandProperty IPAddress -Unique

    Write-Host "Access URLs (after launching sentinel-taskmgr.exe):" -ForegroundColor Cyan
    Write-Host "  Localhost : http://127.0.0.1:$Port"
    foreach ($Ip in $LanIps) {
        Write-Host "  LAN/VPN   : http://${Ip}:$Port"
    }

    Write-Host ""

    # 3. Tailscale Detection & HTTPS Zero-Config Guide
    $TailscaleCmd = Get-Command tailscale -ErrorAction SilentlyContinue
    if ($TailscaleCmd) {
        $TsIp = & tailscale ip -4 2>$null
        if ($LASTEXITCODE -eq 0 -and $TsIp) {
            Write-Host "[OK] Tailscale detected ($TsIp). For automatic HTTPS on Android/PC run:" -ForegroundColor Green
            Write-Host "  tailscale serve --bg $Port"
        }
        else {
            Write-Host "[INFO] Tailscale installed. Sign in via 'tailscale up', then run 'tailscale serve --bg $Port'." -ForegroundColor Yellow
        }
    }
    else {
        Write-Host "[TIP] Tailscale CLI not detected. Install from https://tailscale.com/download/windows to access securely outside LAN via:" -ForegroundColor Yellow
        Write-Host "  tailscale serve --bg $Port"
    }
}
else {
    Write-Host "Mode                   : Outbound Reverse WebSocket Agent" -ForegroundColor Green
    Write-Host "Hub Target             : $AgentConnect"
    if ([string]::IsNullOrWhiteSpace($AgentToken)) {
        throw "-AgentToken is required when -AgentConnect is specified."
    }
}

# 4. Optional Scheduled Task Auto-Start (Hub or Reverse Agent)
if ($InstallStartupTask) {
    if (-not (Test-Path $ExePath)) {
        throw "Sentinel binary not found at $ExePath. Run scripts\build-release.ps1 first."
    }

    $TaskName = if ($IsReverseAgent) { "SentinelTaskManagerAgent" } else { "SentinelTaskManager" }
    $ArgString = if ($IsReverseAgent) {
        "--agent-connect `"$AgentConnect`" --agent-token `"$AgentToken`" --agent-name `"$AgentName`" --data-dir `"$BackendDir\data`""
    }
    else {
        "--bind 0.0.0.0:$Port --data-dir `"$BackendDir\data`" --static-dir `"$BackendDir\static-web`""
    }

    $Action = New-ScheduledTaskAction -Execute $ExePath -Argument $ArgString -WorkingDirectory $BackendDir
    $Trigger = New-ScheduledTaskTrigger -AtLogOn
    $Level = if ($RunElevated) { "Highest" } else { "Limited" }
    $PrincipalTask = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel $Level

    Register-ScheduledTask -TaskName $TaskName -Action $Action -Trigger $Trigger -Principal $PrincipalTask -Force | Out-Null
    Write-Host ""
    Write-Host "[OK] Scheduled Task '$TaskName' registered (AtLogOn, RunLevel=$Level)." -ForegroundColor Green
}
