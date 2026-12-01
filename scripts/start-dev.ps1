[CmdletBinding()]
param(
    [int]$BackendPort = 9470,
    [int]$VitePort = 5173
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$FrontendDir = Join-Path $RootDir "frontend-web"
$BackendDir = Join-Path $RootDir "backend-rust"

Write-Host "Starting Sentinel Rust Backend (127.0.0.1:$BackendPort) & Vite Dev Server ($VitePort)..." -ForegroundColor Cyan

$BackendProc = Start-Process -FilePath "cargo" `
    -ArgumentList "run -- --bind 127.0.0.1:$BackendPort --cors-origin http://localhost:$VitePort" `
    -WorkingDirectory $BackendDir `
    -PassThru

try {
    Push-Location $FrontendDir
    npm run dev -- --port $VitePort
}
finally {
    Pop-Location
    if ($BackendProc -and -not $BackendProc.HasExited) {
        Stop-Process -Id $BackendProc.Id -Force -ErrorAction SilentlyContinue
    }
}
