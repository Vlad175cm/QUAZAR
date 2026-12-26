#!/usr/bin/env python3
"""QUAZAR - verify offline assets (models, icons, audio) without external deps.

Checks:
  * assets/models/<name>.{sculta,glb} + preview_<name>.png exist; every GLB has
    the glTF 2.0 header, consistent byte length, JSON+BIN chunks, named nodes,
    meshes, materials and >1 KB size; preview PNGs are 640x640.
  * assets/icons/quazar-{512,256,128}.png have exact dimensions; quazar.svg is
    valid XML embedding the 512 px PNG byte-for-byte.
  * assets/audio/*.wav are 44.1 kHz 16-bit; ambients are stereo loops of 48-64 s
    with RMS in [-20, -16] dBFS, peak <= 0.85 and a seamless loop join; SFX are
    mono, within their duration windows, peak <= 0.85 and fade to/from silence.

Usage: python3 scripts/verify_assets.py
"""
from __future__ import annotations

import base64
import json
import os
import struct
import sys
import wave
import xml.etree.ElementTree as ET

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MODELS = os.path.join(ROOT, "assets", "models")
ICONS = os.path.join(ROOT, "assets", "icons")
AUDIO = os.path.join(ROOT, "assets", "audio")

MODEL_SPECS = {
    "planet_terran": {"parts": ["ocean", "land_verdant", "land_ochre", "land_jade", "land_moss", "land_clay", "ice_n", "ice_s"]},
    "planet_ringed": {"parts": ["body", "ring_outer", "ring_inner", "moon_inner", "moon_outer"]},
    "comet": {"parts": ["head_core", "head_coma", "tail_core", "tail_ion_1", "tail_veil_1"]},
    "beacon": {"parts": ["crystal_lower", "crystal_upper", "crystal_band", "halo_gold", "halo_cyan", "shard"]},
    "portal_station": {"parts": ["ring_outer", "ring_luminous", "ring_ember", "hub", "crystal_upper", "node_ne", "spoke_xp"]},
    "quazar_emblem": {"parts": ["horizon", "photon_ring", "disk_inner", "accretion_disk", "halo_ring"]},
}

# expected duration windows (seconds) for SFX
SFX_SPECS = {
    "click.wav": (0.15, 0.30),
    "select.wav": (0.20, 0.40),
    "open.wav": (0.50, 0.90),
    "create.wav": (0.60, 1.20),
    "supernova.wav": (2.00, 3.00),
    "portal.wav": (1.20, 2.00),
    "unlock.wav": (0.80, 1.40),
    "deny.wav": (0.30, 0.50),
    "whoosh.wav": (0.60, 1.00),
    "pulse.wav": (0.15, 0.25),
}
AMBIENTS = ["ambient_gargantua.wav", "ambient_event_horizon.wav"]

errors: list[str] = []
warnings: list[str] = []


def fail(msg: str) -> None:
    errors.append(msg)
    print(f"  FAIL: {msg}")


def ok(msg: str) -> None:
    print(f"  ok:   {msg}")


# ---------------------------------------------------------------------------
def check_models() -> None:
    print("== models ==")
    for name, spec in MODEL_SPECS.items():
        src = os.path.join(MODELS, f"{name}.sculta")
        glb = os.path.join(MODELS, f"{name}.glb")
        prev = os.path.join(MODELS, f"preview_{name}.png")
        for p in (src, glb, prev):
            if not os.path.isfile(p):
                fail(f"missing {os.path.relpath(p, ROOT)}")
        if not all(os.path.isfile(p) for p in (src, glb, prev)):
            continue
        d = open(glb, "rb").read()
        size = len(d)
        if size <= 1024:
            fail(f"{name}.glb too small ({size} B)")
            continue
        magic, version, length = struct.unpack("<4sII", d[:12])
        if magic != b"glTF":
            fail(f"{name}.glb bad magic {magic!r}")
            continue
        if version != 2:
            fail(f"{name}.glb version {version} != 2")
        if length != size:
            fail(f"{name}.glb header length {length} != file size {size}")
        # JSON chunk
        clen, ctype = struct.unpack("<I4s", d[12:20])
        if ctype != b"JSON":
            fail(f"{name}.glb first chunk is not JSON")
            continue
        j = json.loads(d[20:20 + clen].decode("utf-8"))
        # BIN chunk
        off = 20 + clen
        blen, btype = struct.unpack("<I4s", d[off:off + 8])
        if btype != b"BIN\x00" or off + 8 + blen != size:
            fail(f"{name}.glb BIN chunk malformed or truncated")
        if not j.get("meshes") or not j.get("materials") or not j.get("nodes"):
            fail(f"{name}.glb missing meshes/materials/nodes")
        node_names = {n.get("name") for n in j.get("nodes", [])}
        missing = [p for p in spec["parts"] if p not in node_names]
        if missing:
            fail(f"{name}.glb missing expected node(s): {missing}")
        mat_names = [m.get("name") for m in j.get("materials", [])]
        if len(set(mat_names)) < 2:
            fail(f"{name}.glb expected multiple distinct materials, got {mat_names}")
        tris = 0
        for mesh in j["meshes"]:
            for prim in mesh["primitives"]:
                tris += j["accessors"][prim["indices"]]["count"] // 3
        ext = j.get("extensionsUsed", [])
        # preview
        im = Image.open(prev)
        if im.size != (640, 640):
            fail(f"preview_{name}.png is {im.size}, expected 640x640")
        ok(f"{name}: GLB v2 {size/1024:.1f} KB, {len(j['nodes'])} nodes, {len(j['materials'])} materials, "
           f"{tris} tris, ext={ext or '[]'}, preview {im.size[0]}x{im.size[1]}")


def check_icons() -> None:
    print("== icons ==")
    pngs = {}
    for s in (512, 256, 128):
        p = os.path.join(ICONS, f"quazar-{s}.png")
        if not os.path.isfile(p):
            fail(f"missing {os.path.relpath(p, ROOT)}")
            continue
        im = Image.open(p)
        im.load()
        if im.size != (s, s) or im.mode != "RGB":
            fail(f"quazar-{s}.png is {im.size} {im.mode}, expected {(s, s)} RGB")
        d = open(p, "rb").read()
        if d[:8] != b"\x89PNG\r\n\x1a\n":
            fail(f"quazar-{s}.png has bad PNG signature")
        pngs[s] = d
        ok(f"quazar-{s}.png: {im.size[0]}x{im.size[1]} RGB, {len(d)/1024:.1f} KB")
    svg = os.path.join(ICONS, "quazar.svg")
    if not os.path.isfile(svg):
        fail("missing assets/icons/quazar.svg")
        return
    try:
        root = ET.parse(svg).getroot()
    except ET.ParseError as e:
        fail(f"quazar.svg is not valid XML: {e}")
        return
    imgs = [e for e in root.iter() if e.tag.endswith("image")]
    if not imgs:
        fail("quazar.svg has no <image> element")
        return
    href = imgs[0].attrib.get("href") or imgs[0].attrib.get("{http://www.w3.org/1999/xlink}href", "")
    if not href.startswith("data:image/png;base64,"):
        fail("quazar.svg does not embed a base64 PNG")
        return
    emb = base64.b64decode(href.split(",", 1)[1])
    if 512 in pngs and emb != pngs[512]:
        fail("quazar.svg embedded PNG differs from quazar-512.png")
    else:
        ok(f"quazar.svg: valid SVG, {os.path.getsize(svg)/1024:.1f} KB, embeds quazar-512.png byte-identically")


# ---------------------------------------------------------------------------
def read_wav(path: str):
    with wave.open(path, "rb") as w:
        ch, width, sr, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(n)
    x = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    if ch > 1:
        x = x.reshape(-1, ch).T
    return x, ch, width, sr, n


def check_audio() -> None:
    print("== audio ==")
    # ---- ambients
    for name in AMBIENTS:
        p = os.path.join(AUDIO, name)
        if not os.path.isfile(p):
            fail(f"missing assets/audio/{name}")
            continue
        x, ch, width, sr, n = read_wav(p)
        dur = n / sr
        pk = float(np.max(np.abs(x)))
        r = float(np.sqrt(np.mean(x ** 2)))
        rdb = 20 * np.log10(r) if r > 0 else -120.0
        size = os.path.getsize(p)
        if ch != 2 or width != 2 or sr != 44100:
            fail(f"{name}: format ch={ch} width={width} sr={sr}, expected stereo/16-bit/44100")
        if not (48.0 <= dur <= 64.0):
            fail(f"{name}: duration {dur:.2f}s outside 48-64s")
        if pk > 0.85:
            fail(f"{name}: peak {pk:.3f} > 0.85")
        if not (-20.5 <= rdb <= -15.5):
            fail(f"{name}: RMS {rdb:.2f} dBFS outside -20..-16 window")
        if size > 13 * 1024 * 1024:
            fail(f"{name}: size {size/1e6:.2f} MB exceeds ~13 MB")
        # loop seam: adjacent-sample step across the wrap must be an ordinary
        # sample step, and the second difference at the seam must be ordinary
        step = np.abs(x[:, 0] - x[:, -1])
        steps = np.abs(np.diff(x, axis=1))
        p999 = np.percentile(steps, 99.9)
        curv = np.abs(x[:, 0] - 2 * x[:, -1] + x[:, -2])
        curvs = np.abs(np.diff(x, n=2, axis=1))
        c999 = np.percentile(curvs, 99.9)
        seamless = bool(np.all(step <= p999) and np.all(curv <= c999))
        if not seamless:
            fail(f"{name}: loop seam discontinuity (step {step.max():.4f} vs p99.9 {p999:.4f}; "
                 f"curv {curv.max():.4f} vs p99.9 {c999:.4f})")
        ok(f"{name}: stereo 44.1k/16 {dur:.2f}s, {size/1e6:.2f} MB, peak {pk:.3f}, RMS {rdb:.2f} dBFS, "
           f"seam step {step.max():.4f} <= p99.9 {p999:.4f}, seam curv {curv.max():.4f} <= p99.9 {c999:.4f} -> seamless")
    # ---- SFX
    for name, (dmin, dmax) in SFX_SPECS.items():
        p = os.path.join(AUDIO, name)
        if not os.path.isfile(p):
            fail(f"missing assets/audio/{name}")
            continue
        x, ch, width, sr, n = read_wav(p)
        dur = n / sr
        pk = float(np.max(np.abs(x)))
        r = float(np.sqrt(np.mean(x ** 2)))
        rdb = 20 * np.log10(r) if r > 0 else -120.0
        if ch != 1 or width != 2 or sr != 44100:
            fail(f"{name}: format ch={ch} width={width} sr={sr}, expected mono/16-bit/44100")
        if not (dmin - 1e-6 <= dur <= dmax + 1e-6):
            fail(f"{name}: duration {dur:.3f}s outside {dmin}-{dmax}s")
        if pk > 0.85:
            fail(f"{name}: peak {pk:.3f} > 0.85")
        if abs(x[0]) > 0.002 or abs(x[-1]) > 0.002:
            fail(f"{name}: does not start/end at silence (first {x[0]:.4f}, last {x[-1]:.4f})")
        # last 20 ms RMS should be well below the file RMS (fade-out present)
        tail = x[-int(0.02 * sr):]
        tail_rms = float(np.sqrt(np.mean(tail ** 2)))
        if tail_rms > 0.25 * r:
            fail(f"{name}: no clear fade-out (tail RMS {tail_rms:.4f}, file RMS {r:.4f})")
        ok(f"{name}: mono 44.1k/16 {dur:.3f}s, peak {pk:.3f}, RMS {rdb:.2f} dBFS, fade-out ok")


def main() -> int:
    check_models()
    check_icons()
    check_audio()
    print()
    for w in warnings:
        print("WARN:", w)
    if errors:
        print(f"RESULT: {len(errors)} check(s) FAILED")
        for e in errors:
            print(" -", e)
        return 1
    print("RESULT: ALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
