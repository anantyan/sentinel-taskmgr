#!/usr/bin/env bash
set -euo pipefail

ROLE="hub"
HUB_URL=""
TOKEN=""
PORT="9470"
AGENT_NAME="$(scutil --get ComputerName 2>/dev/null || hostname)"
SYSTEM_DAEMON="false"
BIN_SRC=""
STATIC_SRC=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --role)
      ROLE="${2:?missing role}"
      shift 2
      ;;
    --hub-url)
      HUB_URL="${2:?missing hub-url}"
      shift 2
      ;;
    --token)
      TOKEN="${2:?missing token}"
      shift 2
      ;;
    --port)
      PORT="${2:?missing port}"
      shift 2
      ;;
    --name)
      AGENT_NAME="${2:?missing name}"
      shift 2
      ;;
    --system)
      SYSTEM_DAEMON="true"
      shift 1
      ;;
    --bin)
      BIN_SRC="${2:?missing bin path}"
      shift 2
      ;;
    --static-dir)
      STATIC_SRC="${2:?missing static-web path}"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Sentinel Task Manager — macOS launchd Installer (Apple Silicon / Intel)

Usage:
  ./install-macos.sh [--role hub|agent] [--port 9470] [--system]
                     [--hub-url ws://HUB:9470/api/v1/agent/ws]
                     [--token <enrollment_token>] [--name <mac-label>]
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ -z "${BIN_SRC}" ]]; then
  if [[ -x "${ROOT_DIR}/backend-rust/target/release/sentinel-taskmgr" ]]; then
    BIN_SRC="${ROOT_DIR}/backend-rust/target/release/sentinel-taskmgr"
  elif [[ -x "${ROOT_DIR}/backend-rust/target/debug/sentinel-taskmgr" ]]; then
    BIN_SRC="${ROOT_DIR}/backend-rust/target/debug/sentinel-taskmgr"
  else
    echo "Binary not found. Build first with: (cd backend-rust && cargo build --release)" >&2
    exit 1
  fi
fi

if [[ -z "${STATIC_SRC}" ]]; then
  STATIC_SRC="${ROOT_DIR}/backend-rust/static-web"
fi

if [[ "${SYSTEM_DAEMON}" == "true" ]]; then
  if [[ "$(id -u)" -ne 0 ]]; then
    echo "--system requires sudo (installs into /Library/LaunchDaemons)." >&2
    exit 1
  fi
  INSTALL_BIN="/usr/local/bin/sentinel-taskmgr"
  DATA_DIR="/var/lib/sentinel-taskmgr"
  SHARE_STATIC="/usr/local/share/sentinel-taskmgr/static-web"
  LOG_DIR="/var/log"
  PLIST_PATH="/Library/LaunchDaemons/com.sentinel.taskmgr.plist"
else
  INSTALL_BIN="${HOME}/.local/bin/sentinel-taskmgr"
  DATA_DIR="${HOME}/Library/Application Support/sentinel-taskmgr"
  SHARE_STATIC="${DATA_DIR}/static-web"
  LOG_DIR="${HOME}/Library/Logs/sentinel-taskmgr"
  PLIST_PATH="${HOME}/Library/LaunchAgents/com.sentinel.taskmgr.plist"
fi

mkdir -p "$(dirname "${INSTALL_BIN}")" "${DATA_DIR}" "${LOG_DIR}" "$(dirname "${PLIST_PATH}")"
cp "${BIN_SRC}" "${INSTALL_BIN}"
chmod 0755 "${INSTALL_BIN}"

if [[ -d "${STATIC_SRC}" ]]; then
  rm -rf "${SHARE_STATIC}"
  cp -R "${STATIC_SRC}" "${SHARE_STATIC}"
fi

if [[ "${ROLE}" == "agent" ]]; then
  if [[ -z "${HUB_URL}" || -z "${TOKEN}" ]]; then
    echo "--role agent requires both --hub-url and --token." >&2
    exit 1
  fi
  PROGRAM_ARGS_XML="$(cat <<EOF
    <string>${INSTALL_BIN}</string>
    <string>--agent-connect</string>
    <string>${HUB_URL}</string>
    <string>--agent-token</string>
    <string>${TOKEN}</string>
    <string>--agent-name</string>
    <string>${AGENT_NAME}</string>
    <string>--data-dir</string>
    <string>${DATA_DIR}</string>
EOF
)"
else
  PROGRAM_ARGS_XML="$(cat <<EOF
    <string>${INSTALL_BIN}</string>
    <string>--bind</string>
    <string>0.0.0.0:${PORT}</string>
    <string>--data-dir</string>
    <string>${DATA_DIR}</string>
    <string>--static-dir</string>
    <string>${SHARE_STATIC}</string>
EOF
)"
fi

cat > "${PLIST_PATH}" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.sentinel.taskmgr</string>
  <key>ProgramArguments</key>
  <array>
${PROGRAM_ARGS_XML}
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardOutPath</key>
  <string>${LOG_DIR}/sentinel-taskmgr.stdout.log</string>
  <key>StandardErrorPath</key>
  <string>${LOG_DIR}/sentinel-taskmgr.stderr.log</string>
</dict>
</plist>
EOF
chmod 0600 "${PLIST_PATH}"

launchctl unload "${PLIST_PATH}" >/dev/null 2>&1 || true
launchctl load -w "${PLIST_PATH}"

echo ""
echo "=== Sentinel Task Manager Installed (macOS launchd, role=${ROLE}) ==="
echo "Plist Path     : ${PLIST_PATH}"
echo "Logs           : ${LOG_DIR}/sentinel-taskmgr.stderr.log"
if [[ "${ROLE}" == "hub" ]]; then
  echo "Local URL      : http://127.0.0.1:${PORT}"
  if command -v tailscale >/dev/null 2>&1; then
    TS_IP="$(tailscale ip -4 2>/dev/null || true)"
    if [[ -n "${TS_IP}" ]]; then
      echo "Tailscale URL  : http://${TS_IP}:${PORT}"
      echo "Tailscale HTTPS: tailscale serve --bg ${PORT}"
    fi
  fi
fi
