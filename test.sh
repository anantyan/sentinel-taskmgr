#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-all}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKEND_DIR="${ROOT_DIR}/backend-rust"
FRONTEND_DIR="${ROOT_DIR}/frontend-web"
FAILED=0
SUMMARY=()

run_step() {
  local label="$1"
  shift
  local start end secs
  echo ""
  echo "==> ${label}"
  start="$(date +%s)"
  if "$@"; then
    end="$(date +%s)"
    secs=$((end - start))
    echo "[PASS] ${label} (${secs}s)"
    SUMMARY+=("[PASS] ${label} (${secs}s)")
    return 0
  else
    end="$(date +%s)"
    secs=$((end - start))
    echo "[FAIL] ${label} (${secs}s)" >&2
    SUMMARY+=("[FAIL] ${label} (${secs}s)")
    FAILED=1
    return 1
  fi
}

ensure_fe_deps() {
  if ! command -v npm >/dev/null 2>&1; then
    echo "[ERR] Node.js / npm not found. Install from https://nodejs.org" >&2
    exit 1
  fi
  if [[ ! -d "${FRONTEND_DIR}/node_modules" ]]; then
    echo "    Installing frontend dependencies (npm ci)..."
    (cd "${FRONTEND_DIR}" && npm ci)
  fi
}

run_be() {
  if ! command -v cargo >/dev/null 2>&1; then
    echo "[ERR] Rust / cargo not found. Install from https://rustup.rs" >&2
    exit 1
  fi
  (
    cd "${BACKEND_DIR}"
    run_step "Backend: cargo check --all-targets" cargo check --all-targets && \
      run_step "Backend: cargo test" cargo test || true
  )
}

run_fe() {
  ensure_fe_deps
  (
    cd "${FRONTEND_DIR}"
    run_step "Frontend: TypeScript (tsc)" npm run typecheck || true
    run_step "Frontend: Lint & Format (Biome)" npm run check || true
    run_step "Frontend: Unit Tests (Vitest)" npm run test || true
    run_step "Frontend: Production Build (Vite)" npm run build || true
  )
}

run_e2e() {
  ensure_fe_deps
  (cd "${FRONTEND_DIR}" && run_step "E2E: Playwright Suite" npm run test:e2e || true)
}

case "$(echo "${TARGET}" | tr '[:upper:]' '[:lower:]')" in
  all)
    run_be
    run_fe
    ;;
  be|backend)
    run_be
    ;;
  fe|frontend)
    run_fe
    ;;
  e2e)
    run_e2e
    ;;
  help|-h|--help)
    cat <<'EOF'
Sentinel Task Manager - Simple Test CLI
  ./test.sh       Run all Backend + Frontend checks and tests
  ./test.sh be    Run Backend only (cargo check + cargo test)
  ./test.sh fe    Run Frontend only (typecheck + Biome + Vitest + build)
  ./test.sh e2e   Run Playwright E2E suite
EOF
    exit 0
    ;;
  *)
    echo "Unknown target '${TARGET}'. Use: all | be | fe | e2e | --help" >&2
    exit 1
    ;;
esac

echo ""
echo "=== Test Summary ==="
for line in "${SUMMARY[@]}"; do
  echo "  ${line}"
done

exit "${FAILED}"
