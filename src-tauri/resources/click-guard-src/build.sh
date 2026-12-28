#!/usr/bin/env bash
set -euo pipefail

# Builds src-tauri/resources/AetherCoreClickGuard.jar targeting Java 17 bytecode
# so it runs on Java 17 (MC 1.19-1.20.4), Java 21 (MC 1.20.5-1.21.11), and Java 25 (MC 26.x+).
# Usage: ./build.sh /path/to/paper-server.jar

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PAPER_JAR="${1:-}"

if [[ -z "$PAPER_JAR" || ! -f "$PAPER_JAR" ]]; then
  echo "Usage: $0 /path/to/paper-api-or-unpacked-paper.jar" >&2
  exit 1
fi

BUILD_DIR="$(mktemp -d)"
trap 'rm -rf "$BUILD_DIR"' EXIT

javac --release 17 -cp "$PAPER_JAR" -d "$BUILD_DIR" \
  "$SCRIPT_DIR/src/io/aethercore/clickguard/AetherCoreClickGuardPlugin.java"

cp "$SCRIPT_DIR/plugin.yml" "$BUILD_DIR/plugin.yml"
jar cf "$SCRIPT_DIR/../AetherCoreClickGuard.jar" -C "$BUILD_DIR" .
ls -lh "$SCRIPT_DIR/../AetherCoreClickGuard.jar"
