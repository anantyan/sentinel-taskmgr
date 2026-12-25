$Target = if ($args.Count -gt 0) { [string]$args[0] } else { "all" }

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$BackendDir = Join-Path $RootDir "backend-rust"
$FrontendDir = Join-Path $RootDir "frontend-web"
$Results = @()

function Invoke-Step([string]$Label, [scriptblock]$Action) {
    Write-Host ""
    Write-Host "==> $Label" -ForegroundColor Cyan
    $Sw = [Diagnostics.Stopwatch]::StartNew()
    & $Action
    $Code = $LASTEXITCODE
    $Sw.Stop()
    $Secs = [math]::Round($Sw.Elapsed.TotalSeconds, 1)
    if ($Code -eq 0) {
        Write-Host "[PASS] $Label (${Secs}s)" -ForegroundColor Green
        $script:Results += [pscustomobject]@{ Suite = $Label; Status = "PASS"; Seconds = $Secs }
        return $true
    }
    Write-Host "[FAIL] $Label (${Secs}s, exit $Code)" -ForegroundColor Red
    $script:Results += [pscustomobject]@{ Suite = $Label; Status = "FAIL"; Seconds = $Secs }
    return $false
}

function Run-Backend {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "[ERR] Rust / cargo not found. Install from https://rustup.rs" -ForegroundColor Red
        exit 1
    }
    Push-Location $BackendDir
    try {
        $ok = (Invoke-Step "Backend: cargo check --all-targets" { cargo check --all-targets })
        if ($ok) { $null = Invoke-Step "Backend: cargo test" { cargo test } }
    }
    finally {
        Pop-Location
    }
}

function Ensure-FrontendDeps {
    if (-not (Get-Command npm -ErrorAction SilentlyContinue)) {
        Write-Host "[ERR] Node.js / npm not found. Install from https://nodejs.org" -ForegroundColor Red
        exit 1
    }
    if (-not (Test-Path (Join-Path $FrontendDir "node_modules"))) {
        Write-Host "    Installing frontend dependencies (npm ci)..." -ForegroundColor Yellow
        Push-Location $FrontendDir
        try {
            npm ci
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        }
        finally {
            Pop-Location
        }
    }
}

function Run-Frontend {
    Ensure-FrontendDeps
    Push-Location $FrontendDir
    try {
        $null = Invoke-Step "Frontend: TypeScript (tsc)" { npm run typecheck }
        $null = Invoke-Step "Frontend: Lint & Format (Biome)" { npm run check }
        $null = Invoke-Step "Frontend: Unit Tests (Vitest)" { npm run test }
        $null = Invoke-Step "Frontend: Production Build (Vite)" { npm run build }
    }
    finally {
        Pop-Location
    }
}

function Run-E2E {
    Ensure-FrontendDeps
    Push-Location $FrontendDir
    try {
        $null = Invoke-Step "E2E: Playwright Suite" { npm run test:e2e }
    }
    finally {
        Pop-Location
    }
}

switch ($Target.ToLowerInvariant()) {
    "all" {
        Run-Backend
        Run-Frontend
    }
    "be" { Run-Backend }
    "backend" { Run-Backend }
    "fe" { Run-Frontend }
    "frontend" { Run-Frontend }
    "e2e" { Run-E2E }
    { $_ -in @("help", "-h", "--help", "/?") } {
        Write-Host "Sentinel Task Manager - Simple Test CLI" -ForegroundColor Cyan
        Write-Host "  .\test.bat       Run all Backend + Frontend checks and tests"
        Write-Host "  .\test.bat be    Run Backend only (cargo check + cargo test)"
        Write-Host "  .\test.bat fe    Run Frontend only (typecheck + Biome + Vitest + build)"
        Write-Host "  .\test.bat e2e   Run Playwright E2E suite"
        exit 0
    }
    default {
        Write-Host "Unknown target '$Target'. Use: all | be | fe | e2e | --help" -ForegroundColor Red
        exit 1
    }
}

Write-Host ""
Write-Host "=== Test Summary ===" -ForegroundColor Cyan
foreach ($r in $Results) {
    $Color = if ($r.Status -eq "PASS") { "Green" } else { "Red" }
    Write-Host ("  [{0}] {1} ({2}s)" -f $r.Status, $r.Suite, $r.Seconds) -ForegroundColor $Color
}

if ($Results | Where-Object { $_.Status -ne "PASS" }) {
    exit 1
}
exit 0
