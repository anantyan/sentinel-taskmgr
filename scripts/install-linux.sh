#!/usr/bin/env bash
set -euo pipefail

ROLE="hub"
HUB_URL=""
TOKEN=""
PORT="9470"
AGENT_NAME="$(hostname)"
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
Sentinel Task Manager — Linux systemd Installer (x86_64 / arm64)

Usage:
  sudo ./install-linux.sh [--role hub|agent] [--port 9470]
                          [--hub-url ws://HUB:9470/api/v1/agent/ws]
                          [--token <enrollment_token>] [--name <host-label>]
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Please run as root (sudo) to install binary and systemd service." >&2
  exit 1
fi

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

INSTALL_BIN="/usr/local/bin/sentinel-taskmgr"
DATA_DIR="/var/lib/sentinel-taskmgr"
SHARE_STATIC="/usr/local/share/sentinel-taskmgr/static-web"
ENV_FILE="/etc/default/sentinel-taskmgr"
UNIT_FILE="/etc/systemd/system/sentinel-taskmgr.service"

install -d -m 0755 "${DATA_DIR}" "$(dirname "${SHARE_STATIC}")"
install -m 0755 "${BIN_SRC}" "${INSTALL_BIN}"

if [[ -d "${STATIC_SRC}" ]]; then
  rm -rf "${SHARE_STATIC}"
  cp -a "${STATIC_SRC}" "${SHARE_STATIC}"
fi

if [[ "${ROLE}" == "agent" ]]; then
  if [[ -z "${HUB_URL}" || -z "${TOKEN}" ]]; then
    echo "--role agent requires both --hub-url and --token." >&2
    exit 1
  fi
  EXEC_ARGS="--agent-connect ${HUB_URL} --agent-token \${SENTINEL_AGENT_TOKEN} --agent-name ${AGENT_NAME} --data-dir ${DATA_DIR}"
  cat > "${ENV_FILE}" <<EOF
SENTINEL_AGENT_TOKEN=${TOKEN}
RUST_LOG=sentinel_taskmgr=info
EOF
  chmod 0600 "${ENV_FILE}"
else
  EXEC_ARGS="--bind 0.0.0.0:${PORT} --data-dir ${DATA_DIR} --static-dir ${SHARE_STATIC}"
  cat > "${ENV_FILE}" <<'EOF'
RUST_LOG=sentinel_taskmgr=info
EOF
  chmod 0640 "${ENV_FILE}"
fi

cat > "${UNIT_FILE}" <<EOF
[Unit]
Description=Sentinel Task Manager (${ROLE})
After=network-online.target tailscaled.service
Wants=network-online.target

[Service]
Type=simple
EnvironmentFile=${ENV_FILE}
ExecStart=${INSTALL_BIN} ${EXEC_ARGS}
Restart=always
RestartSec=3
LimitNOFILE=65536
NoNewPrivileges=no
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now sentinel-taskmgr.service

echo ""
echo "=== Sentinel Task Manager Installed (Linux systemd, role=${ROLE}) ==="
echo "Service Status : systemctl status sentinel-taskmgr --no-pager"
echo "Logs           : journalctl -u sentinel-taskmgr -f"
if [[ "${ROLE}" == "hub" ]]; then
  LAN_IP="$(hostname -I 2>/dev/null | awk '{print $1}')"
  echo "Local URL      : http://127.0.0.1:${PORT}"
  [[ -n "${LAN_IP}" ]] && echo "LAN URL        : http://${LAN_IP}:${PORT}"
  if command -v tailscale >/dev/null 2>&1; then
    TS_IP="$(tailscale ip -4 2>/dev/null || true)"
    if [[ -n "${TS_IP}" ]]; then
      echo "Tailscale URL  : http://${TS_IP}:${PORT}"
      echo "Tailscale HTTPS: sudo tailscale serve --bg ${PORT}"
    fi
  fi
fi
