#!/usr/bin/env bash
# QUAZAR Pixel Edition -- regenerate + verify every pixel-art / chiptune asset.
# Deterministic: re-running produces byte-identical PNGs and WAVs.
set -euo pipefail

cd "$(dirname "$0")/.."

echo "==> Generating pixel-art sprites, icons and application icons"
python3 scripts/generate_pixel_assets.py

echo
echo "==> Generating chiptune music loops and SFX"
python3 scripts/generate_pixel_audio.py

echo
echo "==> Verifying all assets"
python3 scripts/verify_pixel_assets.py
