[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$FrontendDir = Join-Path $RootDir "frontend-web"
$BackendDir = Join-Path $RootDir "backend-rust"
$StaticWebDir = Join-Path $BackendDir "static-web"

Write-Host "==> [1/3] Building React 19 + Vite production SPA..." -ForegroundColor Cyan
Push-Location $FrontendDir
try {
    if (-not (Test-Path (Join-Path $FrontendDir "node_modules"))) {
        Write-Host "    node_modules missing - running npm ci..." -ForegroundColor Yellow
        npm ci
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
    npm run typecheck
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    npm run build
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
finally {
    Pop-Location
}

Write-Host "==> [2/3] Syncing Vite dist/ -> backend-rust/static-web/ (zero sourcemaps)..." -ForegroundColor Cyan
if (Test-Path $StaticWebDir) {
    Remove-Item -Recurse -Force $StaticWebDir
}
New-Item -ItemType Directory -Force -Path $StaticWebDir | Out-Null
Copy-Item -Recurse -Force (Join-Path $FrontendDir "dist\*") $StaticWebDir

$Maps = Get-ChildItem -Path $StaticWebDir -Recurse -Filter "*.map"
if ($Maps.Count -gt 0) {
    throw "Production static-web contains unexpected sourcemap files!"
}

Write-Host "==> [3/3] Compiling unified Pure-Rust release binary..." -ForegroundColor Cyan
Push-Location $BackendDir
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
finally {
    Pop-Location
}

$ExePath = Join-Path $BackendDir "target\release\sentinel-taskmgr.exe"
$ExeInfo = Get-Item $ExePath
$SizeMb = [math]::Round($ExeInfo.Length / 1MB, 2)

Write-Host ""
Write-Host "Build complete!" -ForegroundColor Green
Write-Host "Binary : $ExePath ($SizeMb MB)"
Write-Host "Static : $StaticWebDir"
Write-Host ""
Write-Host "Run Control Hub:" -ForegroundColor Yellow
Write-Host "  cd `"$BackendDir`"; .\target\release\sentinel-taskmgr.exe --bind 0.0.0.0:9470"
