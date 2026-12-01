#!/bin/sh
set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BINARY_PATH=${OTYA_BINARY_PATH:-"$ROOT_DIR/target/release/otya"}
OUTPUT_DIR=${OTYA_OUTPUT_DIR:-"$ROOT_DIR/dist/packages"}
VERSION=${OTYA_VERSION:-"0.1.0-preview"}
TARGET=${OTYA_TARGET:-"linux-x86_64-gnu"}

if [ "$TARGET" != "linux-x86_64-gnu" ]; then
  echo "Unsupported package target: $TARGET" >&2
  exit 1
fi

if [ ! -x "$BINARY_PATH" ]; then
  echo "Expected an executable CLI binary at $BINARY_PATH" >&2
  exit 1
fi

mkdir -p "$OUTPUT_DIR"
STAGE_DIR=$(mktemp -d)
trap 'rm -rf "$STAGE_DIR"' EXIT HUP INT TERM

install -m 0755 "$BINARY_PATH" "$STAGE_DIR/otya"
cp "$ROOT_DIR/scripts/install-engine-linux.sh" "$STAGE_DIR/install.sh"
cp "$ROOT_DIR/README.md" "$STAGE_DIR/README-ENGINE.md"

cat > "$STAGE_DIR/PACKAGE-INFO.txt" <<EOF
format=otya-cli-archive/v1
product=Otya Engine CLI preview
version=$VERSION
target=$TARGET
source_commit=${GITHUB_SHA:-unknown}
signature_status=unsigned-preview
EOF

ARCHIVE_NAME="otya-engine-$VERSION-$TARGET.tar.gz"
ARCHIVE_PATH="$OUTPUT_DIR/$ARCHIVE_NAME"
tar -czf "$ARCHIVE_PATH" -C "$STAGE_DIR" .
(
  cd "$OUTPUT_DIR"
  sha256sum "$ARCHIVE_NAME" > "$ARCHIVE_NAME.sha256"
)

printf 'Created %s\n' "$ARCHIVE_PATH"
printf 'Created %s.sha256\n' "$ARCHIVE_PATH"
