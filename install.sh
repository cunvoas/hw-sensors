#!/bin/sh
set -e

SERVICE_NAME="hw-sensors"
BINARY_NAME="hw-sensors"
BINARY_PATH="/usr/local/bin/$BINARY_NAME"
SERVICE_PATH="/etc/systemd/system/${SERVICE_NAME}.service"
PORT="${HW_SENSORS_PORT:-1081}"

if [ "$(id -u)" -ne 0 ]; then
    echo "Run as root: sudo $0 [install|uninstall|reinstall]"
    exit 1
fi

cmd="${1:-install}"

uninstall() {
    echo "==> Stopping and disabling service..."
    systemctl stop "$SERVICE_NAME" 2>/dev/null || true
    systemctl disable "$SERVICE_NAME" 2>/dev/null || true

    echo "==> Removing service file..."
    rm -f "$SERVICE_PATH"
    systemctl daemon-reload

    echo "==> Removing binary..."
    rm -f "$BINARY_PATH"

    echo "Uninstalled."
}

install() {
    echo "==> Detecting OS..."
    OS=""
    if [ -f /etc/os-release ]; then
        . /etc/os-release
        OS="$ID"
    fi

    case "$OS" in
        ubuntu|debian|proxmox)
            echo "    Detected: $OS"
            ;;
        *)
            if grep -qi proxmox /etc/os-release 2>/dev/null; then
                echo "    Detected: proxmox"
                OS="proxmox"
            else
                echo "    Unsupported OS: $OS (expected ubuntu/debian/proxmox)"
                exit 1
            fi
            ;;
    esac

    echo "==> Installing dependencies (lm-sensors)..."
    apt-get update -qq
    apt-get install -y -qq lm-sensors

    echo "==> Installing binary..."
    SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
    SRC_BIN="$SCRIPT_DIR/$BINARY_NAME"

    if [ ! -f "$SRC_BIN" ]; then
        echo "    Binary not found at $SRC_BIN"
        exit 1
    fi

    cp "$SRC_BIN" "$BINARY_PATH"
    chmod +x "$BINARY_PATH"

    echo "==> Creating systemd service..."
    cat > "$SERVICE_PATH" <<EOF
[Unit]
Description=HW Sensors API – machine metrics exporter
After=network.target

[Service]
Type=simple
ExecStart=$BINARY_PATH
Environment=HW_SENSORS_PORT=$PORT
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF

    echo "==> Enabling and starting service..."
    systemctl daemon-reload
    systemctl enable "$SERVICE_NAME"
    systemctl restart "$SERVICE_NAME"

    echo "==> Status:"
    systemctl status "$SERVICE_NAME" --no-pager

    echo ""
    echo "Done. API running on http://0.0.0.0:$PORT/metrics"
    echo "Logs: journalctl -u $SERVICE_NAME -f"
    echo "Stop: systemctl stop $SERVICE_NAME"
}

case "$cmd" in
    install)
        install
        ;;
    uninstall)
        uninstall
        ;;
    reinstall)
        uninstall
        install
        ;;
    *)
        echo "Usage: sudo $0 [install|uninstall|reinstall]"
        exit 1
        ;;
esac
