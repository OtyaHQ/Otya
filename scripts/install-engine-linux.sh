#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BINARY_SOURCE="$SCRIPT_DIR/otya"

if [ ! -f "$BINARY_SOURCE" ]; then
  echo "The package is incomplete: expected $BINARY_SOURCE" >&2
  exit 1
fi

HOST_OS=$(uname -s)
HOST_ARCH=$(uname -m)
case "$HOST_OS:$HOST_ARCH" in
  Linux:x86_64|Linux:amd64) ;;
  *)
    echo "This preview package supports Linux x86_64 only; found $HOST_OS/$HOST_ARCH." >&2
    exit 1
    ;;
esac

if [ -z "${HOME:-}" ]; then
  echo "HOME must be set to install the per-user CLI." >&2
  exit 1
fi

INSTALL_DIR=${OTYA_INSTALL_DIR:-"$HOME/.local/bin"}
mkdir -p "$INSTALL_DIR"
install -m 0755 "$BINARY_SOURCE" "$INSTALL_DIR/otya"

printf 'Installed Otya Engine CLI to %s/otya\n' "$INSTALL_DIR"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) printf 'Add this directory to PATH: %s\n' "$INSTALL_DIR" ;;
esac

echo "This installs the headless CLI only; it does not install an Opoint server or run a background service."
"$INSTALL_DIR/otya" version
