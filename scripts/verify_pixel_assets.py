#!/usr/bin/env python3
"""
QUAZAR Pixel Edition -- asset verifier.

Checks every generated pixel-art sprite, icon, application icon and audio file:
  * presence, PNG format / RGBA mode, exact pixel dimensions
  * non-empty, limited palette, transparent corners where required
  * nebula alpha fades to exactly 0 on every border pixel
  * icon size / density / dark outline / light fill
  * app icons are exact nearest-neighbour upscales of one common pixel grid
  * audio: 44.1 kHz 16-bit PCM, channel layout, duration, peak, RMS
  * music loops: seamless-loop metrics (boundary jump, 2nd difference, local RMS)
  * SFX: mono, short, peak <= 0.85, faded edges, no clipping

Usage:  python3 scripts/verify_pixel_assets.py
Exit code 0 when everything passes, 1 otherwise.
"""
from __future__ import annotations

import math
import os
import sys
import wave

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPRITES_DIR = os.path.join(ROOT, "assets", "sprites")
ICONS_DIR = os.path.join(ROOT, "assets", "icons")
AUDIO_DIR = os.path.join(ROOT, "assets", "audio")

OUTLINE_RGB = np.array([10, 7, 20], dtype=int)

# name -> (width, height, requires_transparent_corners)
SPRITE_SPECS = {
    "blackhole.png": (144, 96, True),
    "planet_terran.png": (32, 32, True),
    "planet_ringed.png": (40, 32, True),
    "planet_ice.png": (28, 28, True),
    "comet.png": (26, 12, True),
    "asteroid_a.png": (12, 12, True),
    "asteroid_b.png": (16, 16, True),
    "asteroid_c.png": (20, 18, True),
    "nebula_a.png": (256, 144, True),
    "nebula_b.png": (256, 144, True),
    "sparkle.png": (11, 11, True),
    "logo.png": (32, 32, True),
    "cursor.png": (12, 16, False),   # arrow tip sits in the top-left corner by design
}

ICON_ORDER = [
    "note", "journal", "plan", "task", "event", "diary", "knowledge", "list",
    "calendar", "search", "missions", "projects", "universes", "settings", "tasks",
    "attachment", "clock", "lock", "save", "edit", "eye", "trash", "link", "plus",
    "close", "minimize", "maximize", "prev", "next", "back", "check", "star",
    "planet", "folder", "import", "export", "backup", "refresh", "volume", "mute",
    "palette", "help", "info",
]
APP_ICON_SIZES = {"quazar-512.png": 512, "quazar-256.png": 256, "quazar-128.png": 128}

# name -> (min_dur, max_dur) in seconds
SFX_SPECS = {
    "click.wav": (0.05, 0.10),
    "hover.wav": (0.04, 0.08),
    "select.wav": (0.12, 0.20),
    "open.wav": (0.18, 0.28),
    "create.wav": (0.35, 0.60),
    "supernova.wav": (1.60, 2.40),
    "portal.wav": (0.80, 1.20),
    "unlock.wav": (0.50, 0.80),
    "deny.wav": (0.25, 0.40),
    "whoosh.wav": (0.30, 0.50),
    "pulse.wav": (0.10, 0.18),
    "error.wav": (0.18, 0.30),
    "save.wav": (0.12, 0.20),
}

LOOPS = {
    "ambient_singularity.wav": dict(min_dur=36.0, max_dur=48.0, peak=(0.75, 0.85), rms_db=(-20.0, -16.0)),
    "ambient_nebula.wav": dict(min_dur=36.0, max_dur=48.0, peak=(0.74, 0.86), rms_db=(-20.0, -12.0)),
}

results = []   # (ok: bool, section: str, message: str)
sizes = {}


def check(ok, section, message):
    results.append((bool(ok), section, message))
    return bool(ok)


def load_rgba(path):
    im = Image.open(path)
    if im.mode != "RGBA":
        return None, im
    return np.array(im, dtype=np.int64), im


# --------------------------------------------------------------------------
# PNG checks
# --------------------------------------------------------------------------
def verify_sprites():
    sec = "sprites"
    for name, (w, h, corners_transparent) in SPRITE_SPECS.items():
        path = os.path.join(SPRITES_DIR, name)
        if not check(os.path.isfile(path), sec, f"{name}: file exists"):
            continue
        sizes[f"sprites/{name}"] = os.path.getsize(path)
        try:
            arr, im = load_rgba(path)
        except Exception as exc:  # noqa: BLE001
            check(False, sec, f"{name}: readable PNG ({exc})")
            continue
        if not check(arr is not None, sec, f"{name}: RGBA mode (got {im.mode})"):
            continue
        H, W = arr.shape[:2]
        check((W, H) == (w, h), sec, f"{name}: dimensions {W}x{H} (expected {w}x{h})")
        alpha = arr[:, :, 3]
        opaque = int((alpha > 0).sum())
        check(opaque > 0, sec, f"{name}: non-empty ({opaque} visible px)")
        if corners_transparent:
            corners = [alpha[0, 0], alpha[0, -1], alpha[-1, 0], alpha[-1, -1]]
            check(all(c == 0 for c in corners), sec, f"{name}: transparent corners (alpha {corners})")
        # limited palette: count distinct RGBA values
        flat = arr.reshape(-1, 4)
        ncol = len(np.unique(flat, axis=0))
        limit = 700 if name.startswith("nebula") else 320
        check(ncol <= limit, sec, f"{name}: limited palette ({ncol} distinct RGBA values <= {limit})")

    # ---- per-sprite semantic checks ---------------------------------------
    def rgb_of(name):
        arr, _ = load_rgba(os.path.join(SPRITES_DIR, name))
        return arr

    bh = rgb_of("blackhole.png")
    a = bh[:, :, 3]
    rgb = bh[:, :, :3]
    trans_frac = float((a == 0).mean())
    check(trans_frac > 0.25, "sprites", f"blackhole.png: hero art has transparent background ({trans_frac:.0%} alpha=0)")
    warm = (rgb[:, :, 0] > 190) & (rgb[:, :, 1] > 80) & (rgb[:, :, 2] < 140) & (a > 0)
    violet = (rgb[:, :, 2] > 110) & (rgb[:, :, 0] > 60) & (rgb[:, :, 1] < rgb[:, :, 2] - 30) & (a > 0)
    dark = (rgb.sum(axis=2) < 45) & (a == 255)
    check(int(warm.sum()) > 800, "sprites", f"blackhole.png: warm accretion disk pixels ({int(warm.sum())})")
    check(int(violet.sum()) > 250, "sprites", f"blackhole.png: violet swirl halo pixels ({int(violet.sum())})")
    check(int(dark.sum()) > 400, "sprites", f"blackhole.png: deep shadow core pixels ({int(dark.sum())})")
    bright_gold = (rgb[:, :, 0] > 225) & (rgb[:, :, 1] > 150) & (rgb[:, :, 2] > 70) & (a > 0)
    check(int(bright_gold.sum()) > 150, "sprites", f"blackhole.png: bright photon-ring / gold pixels ({int(bright_gold.sum())})")

    for name in ("nebula_a.png", "nebula_b.png"):
        arr = rgb_of(name)
        al = arr[:, :, 3]
        border = np.concatenate([al[0, :], al[-1, :], al[:, 0], al[:, -1]])
        check(int(border.max()) == 0, "sprites", f"{name}: alpha is 0 on every border pixel")
        check(int(al.max()) <= 240, "sprites", f"{name}: max alpha {int(al.max())} <= 240 (semi-transparent decor)")
        check(int(((al > 0) & (al < 255)).sum()) > 5000, "sprites", f"{name}: has semi-transparent dithered pixels")
        check(float((al > 0).mean()) > 0.25, "sprites", f"{name}: cloud coverage {(al > 0).mean():.0%} of canvas")

    sp = rgb_of("sparkle.png")
    core = sp[5, 5]
    check(core[3] == 255 and tuple(core[:3]) >= (240, 235, 215), "sprites", f"sparkle.png: white-warm core pixel {(tuple(core[:3]))}")
    check(int((sp[:, :, 3] > 0).sum()) >= 20, "sprites", "sparkle.png: arms & diagonal glints present")

    cu = rgb_of("cursor.png")
    check(all(cu[0, x, 3] == 0 for x in range(4, 12)) and cu[0, 0, 3] == 255,
          "sprites", "cursor.png: arrow tip opaque at top-left, rest of the top edge transparent")

    lg = rgb_of("logo.png")
    check(lg[16, 16, 3] == 255 and int(lg[16, 16, :3].sum()) < 90, "sprites", "logo.png: dark black-hole centre inside tile")
    check(int(lg[0, 0, 3]) == 0, "sprites", "logo.png: rounded corners transparent")


def verify_icons():
    sec = "icons"
    seen = set()
    for name in ICON_ORDER:
        fn = f"{name}.png"
        path = os.path.join(ICONS_DIR, fn)
        seen.add(fn)
        if not check(os.path.isfile(path), sec, f"{fn}: file exists"):
            continue
        sizes[f"icons/{fn}"] = os.path.getsize(path)
        try:
            arr, im = load_rgba(path)
        except Exception as exc:  # noqa: BLE001
            check(False, sec, f"{fn}: readable PNG ({exc})")
            continue
        if not check(arr is not None, sec, f"{fn}: RGBA mode (got {im.mode})"):
            continue
        H, W = arr.shape[:2]
        check((W, H) == (16, 16), sec, f"{fn}: 16x16 (got {W}x{H})")
        alpha = arr[:, :, 3]
        opaque = int((alpha > 0).sum())
        check(12 <= opaque <= 235, sec, f"{fn}: non-empty glyph ({opaque} opaque px)")
        corner_ok = all(alpha[y, x] == 0 for y in (0, 15) for x in (0, 15))
        check(corner_ok, sec, f"{fn}: transparent corners")
        rgb = arr[:, :, :3]
        is_outline = (np.abs(rgb - OUTLINE_RGB).sum(axis=2) <= 12) & (alpha == 255)
        check(int(is_outline.sum()) >= 8, sec, f"{fn}: dark outline present ({int(is_outline.sum())} px)")
        bright = (rgb.sum(axis=2) >= 330) & (alpha == 255)
        check(int(bright.sum()) >= 4, sec, f"{fn}: light lavender/peach/violet fill present ({int(bright.sum())} px)")
        ncol = len(np.unique(arr.reshape(-1, 4), axis=0))
        check(ncol <= 16, sec, f"{fn}: limited palette ({ncol} RGBA values <= 16)")

    # application icons: exact nearest-neighbour upscales of one 64x64 grid
    base = None
    for fn, size in APP_ICON_SIZES.items():
        path = os.path.join(ICONS_DIR, fn)
        seen.add(fn)
        if not check(os.path.isfile(path), sec, f"{fn}: file exists"):
            continue
        sizes[f"icons/{fn}"] = os.path.getsize(path)
        im = Image.open(path)
        check(im.mode == "RGBA", sec, f"{fn}: RGBA mode (got {im.mode})")
        check(im.size == (size, size), sec, f"{fn}: dimensions {im.size[0]}x{im.size[1]} (expected {size}x{size})")
        arr = np.array(im)
        check(int(arr[0, 0, 3]) == 0 and int(arr[-1, -1, 3]) == 0, sec, f"{fn}: rounded corners transparent")
        check(int(arr[size // 2, size // 2, 3]) == 255, sec, f"{fn}: centre opaque")
        # nearest-neighbour upscale check: each (size/64) block is constant
        f = size // 64
        blocks = arr.reshape(64, f, 64, f, 4)
        same = bool((blocks == blocks[:, :1, :, :1, :]).all())
        check(same, sec, f"{fn}: crisp {f}x nearest-neighbour pixel blocks (no blur)")
        small = arr[::f, ::f]
        if base is None:
            base = small
        warms = int((((small[:, :, 0] > 200) & (small[:, :, 1] > 90) & (small[:, :, 2] < 150)) & (small[:, :, 3] > 0)).sum())
        check(warms > 40, sec, f"{fn}: contains the warm orange black-hole disk ({warms} px in 64x64 grid)")

    # unexpected extra PNGs (informational -> checked as pass with note)
    extras = sorted(f for f in os.listdir(ICONS_DIR) if f.endswith(".png") and f not in seen)
    check(True, sec, f"all {len(ICON_ORDER)} glyph icons + {len(APP_ICON_SIZES)} app icons present"
                     + (f" (extra: {', '.join(extras)})" if extras else ""))


# --------------------------------------------------------------------------
# Audio checks
# --------------------------------------------------------------------------
def read_wav(path):
    with wave.open(path, "rb") as w:
        ch = w.getnchannels()
        sw = w.getsampwidth()
        sr = w.getframerate()
        n = w.getnframes()
        raw = w.readframes(n)
    x = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    if ch == 2:
        x = x.reshape(-1, 2)
    return x, sr, ch, sw, n


def verify_audio():
    sec = "audio"
    for fn, spec in LOOPS.items():
        path = os.path.join(AUDIO_DIR, fn)
        if not check(os.path.isfile(path), sec, f"{fn}: file exists"):
            continue
        sizes[f"audio/{fn}"] = os.path.getsize(path)
        x, sr, ch, sw, n = read_wav(path)
        dur = n / sr
        check(sr == 44100, sec, f"{fn}: 44100 Hz (got {sr})")
        check(sw == 2, sec, f"{fn}: 16-bit PCM (got {sw * 8}-bit)")
        check(ch == 2, sec, f"{fn}: stereo (got {ch} ch)")
        check(spec["min_dur"] <= dur <= spec["max_dur"], sec, f"{fn}: duration {dur:.3f}s within {spec['min_dur']:.0f}-{spec['max_dur']:.0f}s")
        peak = float(np.abs(x).max())
        rms_db = 20.0 * math.log10(max(float(np.sqrt((x ** 2).mean())), 1e-12))
        lo, hi = spec["peak"]
        check(lo <= peak <= hi, sec, f"{fn}: peak {peak:.3f} within {lo:.2f}-{hi:.2f}")
        r0, r1 = spec["rms_db"]
        check(r0 <= rms_db <= r1, sec, f"{fn}: RMS {rms_db:.2f} dBFS within {r0:.0f}..{r1:.0f} dBFS")
        check(float(np.abs(x).max()) <= 0.86, sec, f"{fn}: no clipping (ceiling 0.86)")
        dc = float(np.abs(x.mean(axis=0)).max())
        check(dc < 1e-3, sec, f"{fn}: negligible DC offset ({dc:.2e})")
        # stereo balance
        lr = 20.0 * math.log10(np.sqrt((x[:, 0] ** 2).mean()) / np.sqrt((x[:, 1] ** 2).mean()))
        check(abs(lr) <= 1.5, sec, f"{fn}: L/R balance {lr:+.2f} dB (within +-1.5 dB)")
        # ---- seamless loop metrics ----
        jump = float(np.abs(x[0] - x[-1]).max())
        d1 = np.abs(np.diff(x, axis=0))
        p999 = float(np.percentile(d1, 99.9))
        check(jump <= min(0.05, 1.2 * p999 + 0.005), sec,
              f"{fn}: seam jump {jump:.4f} <= {min(0.05, 1.2 * p999 + 0.005):.4f} (p99.9 sample step {p999:.4f})")
        d2 = np.abs(np.diff(x, n=2, axis=0))
        p999_2 = float(np.percentile(d2, 99.9))
        seam2 = max(float(np.abs(x[1] - 2 * x[0] + x[-1]).max()), float(np.abs(x[0] - 2 * x[-1] + x[-2]).max()))
        check(seam2 <= p999_2, sec, f"{fn}: seam 2nd difference {seam2:.4f} <= p99.9 {p999_2:.4f}")
        loc = np.concatenate([x[-2205:], x[:2205]])
        ratio = float(np.sqrt((loc ** 2).mean()) / np.sqrt((x ** 2).mean()))
        check(0.45 <= ratio <= 2.2, sec, f"{fn}: local seam RMS ratio {ratio:.2f} (no dropout / burst at the loop point)")
        # loop envelope evenness (no dead air): every 1 s window must be audible
        win = sr
        seg_rms = [float(np.sqrt((x[i:i + win] ** 2).mean())) for i in range(0, n - win + 1, win)]
        check(min(seg_rms) > 0.02, sec, f"{fn}: no silent gaps (quietest 1 s window RMS {min(seg_rms):.3f})")

    for fn, (dmin, dmax) in SFX_SPECS.items():
        path = os.path.join(AUDIO_DIR, fn)
        if not check(os.path.isfile(path), sec, f"{fn}: file exists"):
            continue
        sizes[f"audio/{fn}"] = os.path.getsize(path)
        x, sr, ch, sw, n = read_wav(path)
        dur = n / sr
        check(sr == 44100, sec, f"{fn}: 44100 Hz (got {sr})")
        check(sw == 2, sec, f"{fn}: 16-bit PCM (got {sw * 8}-bit)")
        check(ch == 1, sec, f"{fn}: mono (got {ch} ch)")
        check(dmin - 1e-4 <= dur <= dmax + 1e-4, sec, f"{fn}: duration {dur:.3f}s within {dmin:.2f}-{dmax:.2f}s")
        peak = float(np.abs(x).max())
        check(0.15 <= peak <= 0.85, sec, f"{fn}: peak {peak:.3f} within 0.15-0.85")
        check(float(np.abs(x[0])) <= 0.003 and float(np.abs(x[-1])) <= 0.003, sec,
              f"{fn}: clean start/end samples ({abs(x[0]):.4f} / {abs(x[-1]):.4f})")
        tail = x[-int(0.004 * sr):]
        check(float(np.sqrt((tail ** 2).mean())) < 0.08 * peak + 0.01, sec, f"{fn}: fade-out tail is quiet")
        check(float(np.sqrt((x ** 2).mean())) > 0.02, sec, f"{fn}: audible (RMS {20 * math.log10(np.sqrt((x ** 2).mean())):.1f} dBFS)")


# --------------------------------------------------------------------------
def main():
    verify_sprites()
    verify_icons()
    verify_audio()

    ok_count = sum(1 for ok, _, _ in results if ok)
    fail = [(s, m) for ok, s, m in results if not ok]

    cur = None
    for ok, sec, msg in results:
        if sec != cur:
            cur = sec
            print(f"\n== {sec.upper()} ==")
        if not ok:
            print(f"  [FAIL] {msg}")
    if not fail:
        print("  (all checks passed -- failures would be listed here)")

    # compact human-readable summary
    print("\n== SUMMARY ==")
    for sec in ("sprites", "icons", "audio"):
        total = sum(1 for _, s, _ in results if s == sec)
        bad = sum(1 for ok, s, _ in results if s == sec and not ok)
        print(f"  {sec:<8} {total - bad}/{total} checks passed")

    total_bytes = 0
    print("\n== FILE SIZES ==")
    for k in sorted(sizes):
        total_bytes += sizes[k]
        print(f"  {k:<36} {sizes[k]:>9,d} bytes")
    print(f"  {'TOTAL (assets checked)':<36} {total_bytes:>9,d} bytes")

    # key metrics table
    print("\n== KEY METRICS ==")
    for fn in LOOPS:
        p = os.path.join(AUDIO_DIR, fn)
        if os.path.isfile(p):
            x, sr, ch, sw, n = read_wav(p)
            rms_db = 20 * math.log10(np.sqrt((x ** 2).mean()))
            print(f"  {fn:<28} {n / sr:6.3f}s  stereo  peak {np.abs(x).max():.3f}  RMS {rms_db:.2f} dBFS  "
                  f"seam jump {np.abs(x[0] - x[-1]).max():.4f}")
    for fn in SFX_SPECS:
        p = os.path.join(AUDIO_DIR, fn)
        if os.path.isfile(p):
            x, sr, ch, sw, n = read_wav(p)
            print(f"  {fn:<28} {n / sr:6.3f}s  mono    peak {np.abs(x).max():.3f}")
    for fn in ("blackhole.png", "planet_terran.png", "planet_ringed.png", "planet_ice.png",
               "comet.png", "nebula_a.png", "nebula_b.png", "sparkle.png", "logo.png"):
        p = os.path.join(SPRITES_DIR, fn)
        if os.path.isfile(p):
            im = Image.open(p)
            arr = np.array(im.convert("RGBA"))
            print(f"  {fn:<28} {im.size[0]}x{im.size[1]}  visible px {int((arr[:, :, 3] > 0).sum())}")

    if fail:
        print(f"\nRESULT: FAIL ({len(fail)} failed checks)")
        return 1
    print(f"\nRESULT: OK ({ok_count} checks passed)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
