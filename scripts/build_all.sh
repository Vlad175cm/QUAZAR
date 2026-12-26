#!/usr/bin/env bash
# QUAZAR - rebuild every offline asset (models, audio, icons) and verify them.
#   bash scripts/build_all.sh
# Roughly 2-3 minutes on a laptop CPU. Deterministic (fixed seeds).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "=== [1/4] models (Sculta) ================================================"
bash scripts/build_models.sh

echo
echo "=== [2/4] audio (numpy + wave) =========================================="
python3 scripts/generate_audio.py

echo
echo "=== [3/4] icon (numpy + PIL ray tracer) ================================="
python3 scripts/render_icon.py

echo
echo "=== [4/4] verify all assets ============================================="
python3 scripts/verify_assets.py
