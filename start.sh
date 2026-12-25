#!/usr/bin/env bash
set -euo pipefail

PORT="9470"
REBUILD="false"
NO_OPEN="false"
INSTALL_SERVICE="false"
NO_SUDO="false"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --port)
      PORT="${2:?missing port}"
      shift 2
      ;;
    --rebuild)
      REBUILD="true"
      shift 1
      ;;
    --no-open)
      NO_OPEN="true"
      shift 1
      ;;
    --install)
      INSTALL_SERVICE="true"
      shift 1
      ;;
    --no-sudo)
      NO_SUDO="true"
      shift 1
      ;;
    -h|--help)
      cat <<'EOF'
Sentinel Task Manager - One-Command Launcher (macOS / Linux)
  ./start.sh               Build if needed, set OS firewall/service hints, run & open browser
  ./start.sh --port 9480   Run on a custom port
  ./start.sh --install     Install as a background systemd / launchd service
  ./start.sh --rebuild     Force rebuild frontend + Rust release binary
  ./start.sh --no-open     Do not auto-open the browser
  ./start.sh --no-sudo     Skip optional sudo firewall step on Linux
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1 (try ./start.sh --help)" >&2
      exit 1
      ;;
  esac
done

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FRONTEND_DIR="${ROOT_DIR}/frontend-web"
BACKEND_DIR="${ROOT_DIR}/backend-rust"
STATIC_DIR="${BACKEND_DIR}/static-web"
DATA_DIR="${BACKEND_DIR}/data"
BIN_PATH="${BACKEND_DIR}/target/release/sentinel-taskmgr"
HEALTH_URL="http://127.0.0.1:${PORT}/api/v1/health/readiness"
OS_NAME="$(uname -s)"

print_urls() {
  echo ""
  echo "Open Sentinel Task Manager:"
  echo "  This device : http://127.0.0.1:${PORT}"
  if [[ "${OS_NAME}" == "Linux" ]] && command -v hostname >/dev/null 2>&1; then
    for ip in $(hostname -I 2>/dev/null || true); do
      [[ "${ip}" == *:* ]] && continue
      echo "  LAN / VPN   : http://${ip}:${PORT}"
    done
  elif [[ "${OS_NAME}" == "Darwin" ]] && command -v ipconfig >/dev/null 2>&1; then
    mac_ip="$(ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || true)"
    [[ -n "${mac_ip}" ]] && echo "  LAN         : http://${mac_ip}:${PORT}"
  fi
  if command -v tailscale >/dev/null 2>&1; then
    ts_ip="$(tailscale ip -4 2>/dev/null || true)"
    [[ -n "${ts_ip}" ]] && echo "  Tailscale   : http://${ts_ip}:${PORT}  (HTTPS: tailscale serve --bg ${PORT})"
  fi
  echo ""
}

open_browser() {
  [[ "${NO_OPEN}" == "true" ]] && return 0
  if [[ "${OS_NAME}" == "Darwin" ]] && command -v open >/dev/null 2>&1; then
    (for _ in $(seq 1 30); do curl -sf "${HEALTH_URL}" >/dev/null 2>&1 && { open "http://127.0.0.1:${PORT}"; break; }; sleep 0.3; done) &
  elif [[ "${OS_NAME}" == "Linux" ]] && command -v xdg-open >/dev/null 2>&1; then
    (for _ in $(seq 1 30); do curl -sf "${HEALTH_URL}" >/dev/null 2>&1 && { xdg-open "http://127.0.0.1:${PORT}" >/dev/null 2>&1 || true; break; }; sleep 0.3; done) &
  fi
}

# 1. Already running?
if command -v curl >/dev/null 2>&1 && curl -sf "${HEALTH_URL}" 2>/dev/null | grep -q "sentinel-taskmgr"; then
  echo "[OK] Sentinel Task Manager is already running on port ${PORT}."
  print_urls
  [[ "${NO_OPEN}" == "false" && "${OS_NAME}" == "Darwin" ]] && command -v open >/dev/null 2>&1 && open "http://127.0.0.1:${PORT}"
  [[ "${NO_OPEN}" == "false" && "${OS_NAME}" == "Linux" ]] && command -v xdg-open >/dev/null 2>&1 && (xdg-open "http://127.0.0.1:${PORT}" >/dev/null 2>&1 || true)
  exit 0
fi

# 2. Auto-build on first run or --rebuild
if [[ "${REBUILD}" == "true" || ! -x "${BIN_PATH}" || ! -f "${STATIC_DIR}/index.html" ]]; then
  missing=()
  command -v node >/dev/null 2>&1 || missing+=("Node.js 22+ (https://nodejs.org)")
  command -v npm >/dev/null 2>&1 || missing+=("npm (bundled with Node.js)")
  command -v cargo >/dev/null 2>&1 || missing+=("Rust / cargo (https://rustup.rs)")
  if [[ ${#missing[@]} -gt 0 ]]; then
    echo "[ERR] First-time build needs these tools installed:" >&2
    printf '  - %s\n' "${missing[@]}" >&2
    exit 1
  fi

  echo "==> [1/3] Building frontend SPA..."
  (
    cd "${FRONTEND_DIR}"
    [[ -d node_modules ]] || npm ci
    npm run build
  )

  echo "==> [2/3] Syncing dist/ -> backend-rust/static-web/..."
  rm -rf "${STATIC_DIR}"
  mkdir -p "${STATIC_DIR}"
  cp -a "${FRONTEND_DIR}/dist/." "${STATIC_DIR}/"

  echo "==> [3/3] Compiling unified Rust release binary..."
  (cd "${BACKEND_DIR}" && cargo build --release)
fi

# 3. Optional OS background service install
if [[ "${INSTALL_SERVICE}" == "true" ]]; then
  if [[ "${OS_NAME}" == "Linux" ]]; then
    exec sudo "${ROOT_DIR}/scripts/install-linux.sh" --role hub --port "${PORT}"
  elif [[ "${OS_NAME}" == "Darwin" ]]; then
    exec "${ROOT_DIR}/scripts/install-macos.sh" --role hub --port "${PORT}"
  fi
fi

# 4. Optional Linux firewall permission helper
if [[ "${OS_NAME}" == "Linux" && "${NO_SUDO}" == "false" ]] && command -v ufw >/dev/null 2>&1; then
  if sudo -n ufw status 2>/dev/null | grep -q "Status: active"; then
    if ! sudo -n ufw status | grep -qE "${PORT}/tcp.*ALLOW"; then
      sudo ufw allow "${PORT}/tcp" >/dev/null 2>&1 && echo "[OK] Allowed TCP ${PORT} in UFW firewall." || true
    fi
  elif [[ -t 0 ]] && command -v sudo >/dev/null 2>&1; then
    echo "[INFO] If UFW firewall is enabled, allow LAN access with: sudo ufw allow ${PORT}/tcp"
  fi
fi

print_urls
echo "Starting server (press Ctrl+C to stop)..."
open_browser
exec "${BIN_PATH}" --bind "0.0.0.0:${PORT}" --data-dir "${DATA_DIR}" --static-dir "${STATIC_DIR}"
