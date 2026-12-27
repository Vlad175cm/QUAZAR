#!/usr/bin/env python3
"""Regenerate THIRD_PARTY_NOTICES.md from `cargo metadata` plus asset notes."""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_NOTICES.md"

HEADER = """# QUAZAR — Third-Party Notices

QUAZAR is written in Rust and links the open-source crates listed below.
Versions are pinned in `Cargo.lock`. The list is generated from `cargo metadata`
by `scripts/generate_notices.py`.

## Bundled assets

* **Pixel-art sprites and icons** (`assets/sprites/*.png`, `assets/icons/*.png`)
  are original generated pixel art created by `scripts/generate_pixel_assets.py`
  (Python + Pillow + numpy). The visual direction is inspired by the public
  concept art in `~/Downloads` and by the pixel UI traditions of Stardew Valley
  and Dead Cells, but no third-party art assets are bundled.
* **Chiptune ambient loops and sound effects** (`assets/audio/*.wav`) are
  original deterministic syntheses created by `scripts/generate_pixel_audio.py`
  (numpy + Python standard library). No third-party recordings or copyrighted
  music are bundled.
* **Fonts** (`assets/fonts/`): Press Start 2P (© 2012 The Press Start 2P
  Project Authors), Silkscreen (© 2001 The Silkscreen Project Authors) and
  Pixelify Sans (© 2021 The Pixelify Sans Project Authors), all licensed under
  the SIL Open Font License 1.1; license texts are bundled next to the fonts.
* **Renderer**: the application uses the MIT/Apache-2.0 licensed `macroquad`
  and `miniquad` crates; their transitive dependencies are listed below.

## Rust crates

| Crate | Version | License (as declared) |
|---|---:|---|
"""

FOOTER = """
## Notes

* License strings are reproduced from each crate's Cargo metadata. Some crates
  offer a choice of licenses (e.g. `MIT OR Apache-2.0`); QUAZAR relies on the
  permissive option(s) listed.
* Build-only and target-specific dependencies pulled by Cargo for other
  platforms are included as reported by `cargo metadata`; not every listed
  crate is compiled on Linux x86_64.
* If a license field is empty, the crate did not declare one in its manifest;
  review such crates manually before redistribution.
"""


def esc(text: str) -> str:
    return text.replace("|", "\\|").replace("\n", " ").strip()


def main() -> int:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=ROOT,
        )
    )
    workspace_ids = set(meta.get("workspace_members", []))
    rows = []
    for pkg in meta["packages"]:
        if pkg["id"] in workspace_ids:
            continue
        lic = pkg.get("license") or "not declared"
        rows.append((pkg["name"], pkg["version"], lic))
    rows.sort(key=lambda r: (r[0].lower(), r[1]))
    lines = [HEADER]
    for name, version, lic in rows:
        lines.append(f"| `{esc(name)}` | {esc(version)} | {esc(lic)} |\n")
    lines.append(FOOTER)
    OUT.write_text("".join(lines), encoding="utf-8")
    print(f"wrote {OUT} with {len(rows)} third-party crates")
    return 0


if __name__ == "__main__":
    sys.exit(main())
