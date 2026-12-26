#!/usr/bin/env bash
# QUAZAR - regenerate every Sculta model (GLB export + iso preview PNG).
#
# Usage:
#   scripts/build_models.sh            # rebuild all models
#   scripts/build_models.sh comet      # rebuild only the named model(s)
#
# Each model is evaluated with `sculta eval --strict --scene`, so a non-watertight
# or non-manifold part aborts the build. The output is scanned for warnings and
# the script fails if any part reports WT!=ok / NM!=0.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODELS_DIR="$ROOT/assets/models"
SCULTA="${SCULTA:-sculta}"
VIEW="${VIEW:-iso}"
SIZE="${SIZE:-640}"

ALL_MODELS=(planet_terran planet_ringed comet beacon portal_station quazar_emblem)
if [ "$#" -gt 0 ]; then
  MODELS=("$@")
else
  MODELS=("${ALL_MODELS[@]}")
fi

if ! command -v "$SCULTA" >/dev/null 2>&1; then
  echo "error: sculta not found in PATH (set SCULTA=/path/to/sculta)" >&2
  exit 1
fi
echo "sculta: $("$SCULTA" --version)"
mkdir -p "$MODELS_DIR"

fail=0
for m in "${MODELS[@]}"; do
  src="$MODELS_DIR/$m.sculta"
  glb="$MODELS_DIR/$m.glb"
  png="$MODELS_DIR/preview_$m.png"
  if [ ! -f "$src" ]; then
    echo "FAIL $m: missing $src" >&2
    fail=1
    continue
  fi
  log="$("$SCULTA" eval --strict --scene --out "$glb" --render "$png" --view "$VIEW" --size "$SIZE" "$src" 2>&1)" || {
    echo "$log" >&2
    echo "FAIL $m: sculta eval failed" >&2
    fail=1
    continue
  }
  if echo "$log" | grep -qiE "warn|error|approximat"; then
    echo "FAIL $m: sculta reported warnings:" >&2
    echo "$log" | grep -iE "warn|error|approximat" >&2
    fail=1
    continue
  fi
  parts=$(echo "$log" | sed -n 's/^OK.*parts=\([0-9]*\).*/\1/p' | head -1)
  n_ok=$(echo "$log" | grep -c "WT=ok NM=0" || true)
  n_bad=$(echo "$log" | grep -E "WT=" | grep -vc "WT=ok NM=0" || true)
  tris=$(python3 - "$glb" <<'PY'
import json, struct, sys
d = open(sys.argv[1], "rb").read()
clen, _ = struct.unpack("<I4s", d[12:20])
j = json.loads(d[20:20 + clen])
t = 0
for mesh in j.get("meshes", []):
    for p in mesh["primitives"]:
        t += j["accessors"][p["indices"]]["count"] // 3
print(t)
PY
)
  if [ "$n_bad" != "0" ] || [ "$n_ok" = "0" ]; then
    echo "FAIL $m: non-watertight or non-manifold part detected" >&2
    echo "$log" >&2
    fail=1
    continue
  fi
  printf "OK   %-16s parts=%-3s WT=ok NM=0 (%s parts checked)  tris=%-5s  glb=%sB  preview=%s\n" \
    "$m" "$parts" "$n_ok" "$tris" "$(stat -c%s "$glb")" "$(basename "$png")"
done

if [ "$fail" != "0" ]; then
  echo "build_models: FAILED" >&2
  exit 1
fi
echo "build_models: all ${#MODELS[@]} model(s) rebuilt with --strict (WT=ok NM=0, no warnings)."
