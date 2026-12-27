#!/usr/bin/env python3
"""
QUAZAR Pixel Edition -- pixel-art asset generator.

Regenerates every PNG in assets/sprites/ and assets/icons/ (including the
application icons quazar-512/256/128.png) from code with deterministic seeds.

Everything is original procedural pixel art drawn with palette ramps, ordered
dithering and hand-authored pixel matrices.  No external or copyrighted art.

Usage:  python3 scripts/generate_pixel_assets.py
Needs:  Python 3, Pillow, numpy.
"""
from __future__ import annotations

import math
import os
import sys

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPRITES_DIR = os.path.join(ROOT, "assets", "sprites")
ICONS_DIR = os.path.join(ROOT, "assets", "icons")

# --------------------------------------------------------------------------
# Palette (taken from the QUAZAR Pixel Edition concept art)
# --------------------------------------------------------------------------
OUTLINE = "#0a0714"

# Warm accretion-disk / gold ramp (dark rust -> white-gold)
BH_RAMP = [
    "#2a0f1e", "#46141a", "#64191a", "#862414", "#a8321a", "#c9451c",
    "#e65a20", "#ff7a26", "#ff8a2a", "#ffa23a", "#ffb347", "#ffc35a",
    "#ffd27a", "#ffe6a8", "#fff3d6", "#fffaf0",
]
# Violet swirl ramp
VIOLET_RAMP = [
    "#140e2c", "#1c1438", "#261848", "#32205c", "#3a2466", "#48307e",
    "#563a94", "#6b3fa0", "#7d4cb6", "#8a55c8", "#a262dc", "#b06cf0",
    "#c55ad8", "#e07bd8",
]
SHADOW_RAMP = ["#030208", "#05030d", "#070513", "#0b081a", "#110d26"]


def hexrgb(h: str):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def ramp(hexes):
    return np.array([hexrgb(h) for h in hexes], dtype=np.float64)


BH = ramp(BH_RAMP)
VIO = ramp(VIOLET_RAMP)
SHD = ramp(SHADOW_RAMP)

BAYER4 = np.array([
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
], dtype=np.float64) / 16.0 + 1.0 / 32.0  # thresholds in (0, 1)


def bayer_tile(h, w, ox=0, oy=0):
    yy, xx = np.mgrid[0:h, 0:w]
    return BAYER4[(yy + oy) % 4, (xx + ox) % 4]


def pick_arr(rmp, t, bayer, dither=1.0):
    """Ordered-dither pick from a colour ramp; t in [0,1]."""
    n = len(rmp)
    idx = np.floor(np.clip(t, 0.0, 1.0) * (n - 1) + (bayer - 0.5) * dither + 0.5)
    idx = np.clip(idx, 0, n - 1).astype(int)
    return rmp[idx]


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def save_rgba(arr, path):
    arr = np.clip(np.rint(arr), 0, 255).astype(np.uint8)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    Image.fromarray(arr, "RGBA").save(path, optimize=True)


def new_canvas(w, h):
    return np.zeros((h, w, 4), dtype=np.float64)


def stamp(rgba, mask, color, alpha=255.0):
    """Overwrite pixels where mask is True with an rgb colour and alpha."""
    rgba[mask, 0:3] = color
    rgba[mask, 3] = alpha


def auto_outline(mask, color, alpha=255.0):
    """Return an RGBA layer with 1px 4-neighbour outline around mask."""
    h, w = mask.shape
    rgba = np.zeros((h, w, 4), dtype=np.float64)
    rgba[mask, 0:3] = color
    rgba[mask, 3] = alpha
    grown = np.zeros_like(mask)
    grown[1:, :] |= mask[:-1, :]
    grown[:-1, :] |= mask[1:, :]
    grown[:, 1:] |= mask[:, :-1]
    grown[:, :-1] |= mask[:, 1:]
    ring = grown & ~mask
    rgba[ring, 0:3] = hexrgb(OUTLINE)
    rgba[ring, 3] = 255.0
    return rgba, ring


# ==========================================================================
# 1. HERO BLACK HOLE
# ==========================================================================
def render_blackhole(w, h, cx, cy, rs, a, b, tilt_deg, seed=7, halo=True,
                     sparkles=True):
    """Render a pixel-art Gargantua-like black hole into an RGBA float array.

    cx, cy   : centre (pixel-edge coordinates, e.g. 72, 48 for a 144x96 image)
    rs       : shadow radius in pixels
    a, b     : outer semi-axes of the accretion disk (before tilt)
    tilt_deg : rotation of the disk; positive tilts the right side upward
    """
    rng = np.random.default_rng(seed)
    rgba = new_canvas(w, h)
    yy, xx = np.mgrid[0:h, 0:w]
    dx = xx + 0.5 - cx
    dy = yy + 0.5 - cy
    th = math.radians(tilt_deg)
    ct, st = math.cos(th), math.sin(th)
    u = dx * ct + dy * st
    v = -dx * st + dy * ct
    r = np.hypot(dx, dy)
    bay = BAYER4[yy % 4, xx % 4]
    bay_shift = BAYER4[(yy + 2) % 4, (xx + 1) % 4]

    # ---- 1. violet swirl halo (drawn first, everything else sits on top) ----
    if halo:
        # two wispy spiral bands of violet dust swirling around the disk
        ah = a * 1.10
        bh = b * 1.36 + 1.8
        rho_h = np.sqrt((u / ah) ** 2 + (v / bh) ** 2)
        phi_h = np.arctan2(v / bh, u / ah)
        n1 = 0.55 + 0.45 * np.sin(4.0 * phi_h + 11.0 * (rho_h - 1.0) + 0.9 + 0.8 * np.sin(2.0 * phi_h))
        band1 = np.exp(-((rho_h - 1.02) / 0.115) ** 2) * n1
        ah2 = a * 1.135
        bh2 = b * 1.62 + 3.2
        rho_h2 = np.sqrt((u / ah2) ** 2 + (v / bh2) ** 2)
        phi_h2 = np.arctan2(v / bh2, u / ah2)
        n2 = 0.50 + 0.42 * np.sin(5.0 * phi_h2 - 1.3 + 0.9 * np.sin(2.0 * phi_h2))
        band2 = np.exp(-((rho_h2 - 1.0) / 0.085) ** 2) * n2
        dens = np.clip(np.maximum(band1, band2 * 0.94) * 1.28 - 0.08, 0.0, 1.0)
        # fade the swirl out before it can touch the canvas edge (no hard cuts)
        edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)).astype(float)
        dens *= smoothstep(1.0, 7.0, edge)
        pres = (dens * 1.32 > (bay_shift * 0.88 + 0.10)) & (dens > 0.10)
        vt = np.clip(0.15 + dens * 0.76 + 0.07 * np.sin(7.0 * phi_h + rho_h * 6.0), 0.0, 1.0)
        idx = np.clip(np.floor(vt * (len(VIO) - 1) + (bay - 0.5) * 1.0), 3, len(VIO) - 1).astype(int)
        halo_col = VIO[idx]
        halo_alpha = np.where(dens > 0.62, 255.0, np.where(dens > 0.40, 205.0, 145.0))
        rgba[pres, 0:3] = halo_col[pres]
        rgba[pres, 3] = halo_alpha[pres]

    # ---- 2. back half of the main disk (v < 0), shadow will cover its inside) ----
    rho_in = 0.255
    rho = np.sqrt((u / a) ** 2 + (v / b) ** 2)
    phi = np.arctan2(v / b, u / a)
    t_rad = np.clip((rho - rho_in) / (1.0 - rho_in), 0.0, 1.0)
    inten = 1.0 - 0.58 * t_rad ** 0.8
    swirl = 0.5 + 0.5 * np.sin(5.0 * phi + 9.0 * np.sqrt(rho + 0.12) + 1.3 * np.sin(2.0 * phi + 0.5) + 0.4)
    arcs = 0.66 + 0.36 * swirl
    rings = 0.84 + 0.16 * np.sin(rho * 40.0 + 1.2 * np.sin(3.0 * phi + 0.4))
    asym = 0.94 + 0.11 * (u / a)
    hot = 0.30 * np.exp(-((rho - 0.40) / 0.17) ** 2)
    val = np.clip((inten * arcs * rings * asym + hot) * 1.06, 0.0, 1.0)
    dt_amt = 0.85
    idx = np.floor(val * (len(BH) - 1) + (bay - 0.5) * dt_amt + 0.5)
    idx = np.clip(idx, 0, len(BH) - 1).astype(int)
    disk_col = BH[idx]
    # outermost rim pixels become magenta/violet via dithered overlay
    outer = rho > 0.80
    rim_t = np.clip((rho - 0.80) / 0.20, 0.0, 1.0)
    rim_mix = outer & (bay_shift < rim_t * 0.75)
    disk_col[rim_mix] = VIO[np.clip(8 + (idx[rim_mix] // 2), 0, len(VIO) - 1)]
    # ragged, dithered outer rim: dissolves into the violet halo
    fade = np.clip((1.0 - rho) / 0.075, 0.0, 1.0)
    disk_mask = (rho >= rho_in) & (rho <= 1.0) & (fade * 1.08 > bay_shift * 0.72)
    back = disk_mask & (v < 0.0)
    rgba[back, 0:3] = disk_col[back]
    rgba[back, 3] = 255.0

    # ---- 3. shadow (event horizon) ----
    shadow = r <= rs
    ts = np.clip(r / rs, 0.0, 1.0)
    st_t = np.clip((ts - 0.52) / 0.48, 0.0, 1.0)
    sidx = np.floor(st_t * (len(SHD) - 1) + (bay - 0.5) * 0.9 + 0.5)
    sidx = np.clip(sidx, 0, len(SHD) - 1).astype(int)
    sh_col = SHD[sidx]
    rgba[shadow, 0:3] = sh_col[shadow]
    rgba[shadow, 3] = 255.0

    # ---- 4. photon ring (between shadow and front disk) ----
    ring_d = r - rs
    ang = np.arctan2(dy, dx)
    up = -np.sin(ang)                      # +1 at top, -1 at bottom
    side = np.abs(dx) / np.maximum(r, 1e-6)
    rw_out = 1.80 - 0.50 * side
    ring_mask = (ring_d > -0.35) & (ring_d <= rw_out) & ~shadow
    ring_t = np.clip(0.86 + 0.11 * up - 0.16 * side + 0.03 * np.sin(7.0 * ang), 0.0, 1.0)
    ridx = np.floor((0.56 + ring_t * 0.44) * (len(BH) - 1) + (bay - 0.5) * 0.75 + 0.5)
    ridx = np.clip(ridx, 0, len(BH) - 1).astype(int)
    rgba[ring_mask, 0:3] = BH[ridx][ring_mask]
    rgba[ring_mask, 3] = 255.0
    # thin dark seam between shadow and ring (deepens the silhouette)
    seam = (ring_d > -1.15) & (ring_d <= -0.35) & shadow
    seam_t = np.clip(1.0 + up * 0.25, 0.0, 1.0)
    rgba[seam, 0:3] = SHD[np.clip((seam_t * 2.5).astype(int), 0, 4)][seam]
    rgba[seam, 3] = 255.0

    # ---- 5. lensed arch of the far disk, hugging the top of the shadow ----
    for (A_add, B_add, cy0, base_t, thick0, thick1, dither_pres, mode) in (
        (rs + 0.9, rs + 4.9, 1.6, 0.50, 0.90, 1.35, 0.0, "warm"),
        (rs + 4.6, rs + 9.2, 1.8, 0.30, 0.55, 0.95, 0.42, "cool"),
    ):
        re = np.sqrt((u / A_add) ** 2 + ((v - cy0) / B_add) ** 2)
        gradmag = np.hypot(u / (A_add ** 2), (v - cy0) / (B_add ** 2)) / np.maximum(re, 1e-6)
        d_px = (re - 1.0) / np.maximum(gradmag, 1e-6)
        apex = np.clip(1.0 - np.abs(u) / A_add, 0.0, 1.0)
        thick = thick0 + thick1 * apex
        mask_a = (np.abs(d_px) <= thick) & (v < cy0 - 1.0) & (apex > 0.02)
        if dither_pres > 0:
            mask_a &= ((mask_a & (bay_shift < (1.0 - dither_pres) + dither_pres * apex * 1.4)))
        edge_fall = np.abs(d_px) / np.maximum(thick, 1e-6)
        phi_a = np.arctan2((v - cy0) / B_add, u / A_add)
        noise_a = 0.05 * np.sin(9.0 * phi_a + 1.3)
        if mode == "warm":
            ta = np.clip(base_t + 0.56 * apex ** 1.25 - 0.16 * edge_fall + noise_a, 0.0, 1.0)
            aidx = np.floor(ta * (len(BH) - 1) + (bay - 0.5) * 0.8 + 0.5)
            aidx = np.clip(aidx, 0, len(BH) - 1).astype(int)
            rgba[mask_a, 0:3] = BH[aidx][mask_a]
        else:
            tc = np.clip(0.10 + 0.62 * apex - 0.2 * edge_fall + noise_a, 0.0, 1.0)
            aidx = np.floor(tc * (len(VIO) - 1) + (bay - 0.5) * 1.0 + 0.5)
            aidx = np.clip(aidx, 3, len(VIO) - 1).astype(int)
            rgba[mask_a, 0:3] = VIO[aidx][mask_a]
        rgba[mask_a, 3] = 255.0

    # ---- 6. front half of the disk (v >= 0) crosses in front of the shadow ----
    front = disk_mask & (v >= 0.0)
    rgba[front, 0:3] = disk_col[front]
    rgba[front, 3] = 255.0

    # ---- 6b. bright "inner fire" streak where the front disk crosses the shadow ----
    if rs > 12:
        core = front & (np.abs(u) < a * 0.34) & (np.abs(rho - 0.42) < 0.10)
        core_t = np.clip(0.74 + 0.22 * np.cos(phi * 2.0), 0.0, 1.0)
        cidx = np.floor(core_t * (len(BH) - 1) + (bay - 0.5) * 0.7 + 0.5).astype(int)
        cidx = np.clip(cidx, 0, len(BH) - 1)
        rgba[core, 0:3] = BH[cidx][core]

    # ---- 7. sparkles + stray stars ----
    if sparkles:
        def star(x, y, lv, lh, cols_v, cols_h, core_c=(255, 250, 240)):
            for i in range(1, lv + 1):
                col = cols_v[min(i - 1, len(cols_v) - 1)]
                for sx in ((x,) if i < lv or lh < 2 else (x, x + 1)):
                    yy_, xx_ = y - i, sx
                    if 0 <= yy_ < h and 0 <= xx_ < w:
                        rgba[yy_, xx_, 0:3] = col
                        rgba[yy_, xx_, 3] = 255.0
                yy_ = y + i
                if 0 <= yy_ < h and 0 <= x < w:
                    rgba[yy_, x, 0:3] = col
                    rgba[yy_, x, 3] = 255.0
            for i in range(1, lh + 1):
                col = cols_h[min(i - 1, len(cols_h) - 1)]
                xx_ = x - i
                if 0 <= y < h and 0 <= xx_ < w:
                    rgba[y, xx_, 0:3] = col
                    rgba[y, xx_, 3] = 255.0
                xx_ = x + i
                if 0 <= y < h and 0 <= xx_ < w:
                    rgba[y, xx_, 0:3] = col
                    rgba[y, xx_, 3] = 255.0
            rgba[y, x, 0:3] = core_c
            rgba[y, x, 3] = 255.0

        s = max(1.0, rs / 19.5)
        gold = [hexrgb("#ffb347"), hexrgb("#ffe6a8"), hexrgb("#fffaf0"), hexrgb("#fffaf0")]
        pink = [hexrgb("#8a55c8"), hexrgb("#c55ad8"), hexrgb("#ffd6f5"), hexrgb("#fffaf0")]
        lav = [hexrgb("#6b3fa0"), hexrgb("#b06cf0"), hexrgb("#e6d4ff"), hexrgb("#fffaf0")]
        if rs > 12:
            star(15, 17, 4, 3, pink, pink, (255, 250, 245))
            rgba[13, 19, 0:3] = hexrgb("#ffe6a8"); rgba[13, 19, 3] = 255   # diagonal glint
            rgba[17, 11, 0:3] = hexrgb("#e07bd8"); rgba[17, 11, 3] = 255
            star(128, 13, 3, 3, gold, gold)
            rgba[11, 126, 0:3] = hexrgb("#ffe6a8"); rgba[11, 126, 3] = 255
            star(133, 80, 3, 2, lav, lav)
            star(21, 80, 2, 2, lav, pink)
            # dim pixel stars
            for _ in range(26):
                sx = int(rng.integers(2, w - 2)); sy = int(rng.integers(2, h - 2))
                if rgba[sy, sx, 3] > 0:
                    continue
                col = [hexrgb("#6b3fa0"), hexrgb("#a99cc4"), hexrgb("#ffc35a"),
                       hexrgb("#b06cf0"), hexrgb("#e07bd8")][int(rng.integers(0, 5))]
                rgba[sy, sx, 0:3] = col
                rgba[sy, sx, 3] = 255.0
            # tiny two-pixel crosses
            for (sx, sy, col) in ((44, 9, "#a99cc4"), (104, 84, "#ffc35a"), (118, 24, "#b06cf0")):
                c = hexrgb(col)
                for ax, ay in ((sx, sy), (sx - 1, sy), (sx + 1, sy), (sx, sy - 1), (sx, sy + 1)):
                    if rgba[ay, ax, 3] == 0:
                        rgba[ay, ax, 0:3] = c
                        rgba[ay, ax, 3] = 255.0
        else:
            star(8, 8, 2, 2, gold, gold)
            star(w - 9, h - 10, 2, 1, pink, pink)
    return rgba


def gen_blackhole():
    return render_blackhole(144, 96, 72.0, 48.0, rs=19.5, a=64.0, b=12.6, tilt_deg=9.0, seed=7)


# ==========================================================================
# 2. PLANETS / COMET / ASTEROIDS / NEBULAE / SPARKLE / LOGO / CURSOR
# ==========================================================================
OCEAN_RAMP = ramp(["#0b1c3a", "#0f2a54", "#143c72", "#1b528f", "#256cab", "#3d8ec8", "#72bde2", "#b5e2f4"])
LAND_RAMP = ramp(["#1c382e", "#264e37", "#356d42", "#4a8d4b", "#70ad52", "#9cb858", "#cdb660", "#e6cd80"])
ICE_RAMP = ramp(["#6e94bc", "#96bcdc", "#bddcee", "#dff2fa", "#f8fdff"])
CLOUD_RAMP = ramp(["#7ea2c8", "#a9cbe4", "#d6ecf8", "#f4fcff", "#ffffff"])


def gen_planet_terran():
    W = H = 32
    cx = cy = 16.0
    R = 13.25
    yy, xx = np.mgrid[0:H, 0:W]
    dx = xx + 0.5 - cx
    dy = yy + 0.5 - cy
    r = np.hypot(dx, dy)
    bay = BAYER4[yy % 4, xx % 4]
    rgba = new_canvas(W, H)
    fill = r <= R
    outline = (r <= R + 1.35) & ~fill
    stamp(rgba, outline, hexrgb(OUTLINE), 255)

    nx, ny = dx / R, dy / R
    nz = np.sqrt(np.clip(1.0 - nx * nx - ny * ny, 0.0, 1.0))
    L = np.array([-0.50, -0.62, 0.60]); L = L / np.linalg.norm(L)
    b = nx * L[0] + ny * L[1] + nz * L[2]
    bl = np.clip(b, 0.0, 1.0)

    # ocean base
    t_o = np.clip(0.04 + 1.02 * b, 0.0, 1.0)
    col = pick_arr(OCEAN_RAMP, t_o, bay, dither=0.9)

    # continents (seeded, hand-placed blobs with wobbly coasts)
    continents = [(10.3, 10.4, 5.0, 0.3), (21.8, 14.2, 4.4, 1.4),
                  (13.2, 22.6, 3.6, 2.5), (25.2, 24.0, 2.4, 0.9),
                  (6.6, 18.6, 2.2, 1.9), (19.0, 23.0, 1.9, 0.2)]
    land = np.zeros((H, W), bool)
    elev = np.zeros((H, W))
    shallow = np.zeros((H, W), bool)
    for (px, py, pr, ph) in continents:
        ddx = dx - (px - cx)
        ddy = dy - (py - cy)
        ang = np.arctan2(ddy, ddx)
        rr = np.hypot(ddx, ddy) + 0.8 * np.sin(3.0 * ang + ph) + 0.45 * np.sin(5.0 * ang + 2.0 * ph)
        land |= rr < pr
        elev = np.maximum(elev, np.clip(1.0 - rr / pr, 0.0, 1.0))
        shallow |= (rr >= pr) & (rr < pr + 1.25)
    # shallow water shelves around continents
    sh_t = pick_arr(OCEAN_RAMP, np.clip(t_o + 0.22, 0, 1), bay, dither=0.8)
    col[shallow & ~land] = sh_t[shallow & ~land]
    # land colouring: low = green, interior highlands = ochre
    warm = np.clip((elev - 0.42) * 2.4, 0.0, 1.0) * np.clip(0.55 + 0.5 * np.sin(xx * 0.55 + yy * 0.4 + 0.7), 0, 1)
    t_l = np.clip(0.02 + 0.86 * b + 0.30 * elev + 0.35 * warm, 0.0, 1.0)
    l_col = pick_arr(LAND_RAMP, t_l, bay, dither=0.85)
    # thin beach ring where land meets water on the lit side
    col[land] = l_col[land]

    # polar ice cap (north / upper side is lit) and a small south cap
    cap_n = (ny < -0.70 + 0.07 * np.sin(xx * 0.9 + 0.4)) & (nz > 0)
    cap_s = (ny > 0.86 + 0.04 * np.sin(xx * 1.1)) & (nz > 0)
    ice = cap_n | cap_s
    t_i = np.clip(0.12 + 0.92 * b, 0.0, 1.0)
    i_col = pick_arr(ICE_RAMP, t_i, bay, dither=0.8)
    col[ice & fill] = i_col[ice & fill]

    # swirling cloud systems
    clouds = np.zeros((H, W), bool)
    for (px, py, pr, ph) in [(8.6, 19.6, 2.9, 0.4), (22.6, 8.6, 2.5, 1.8),
                             (18.6, 25.4, 1.7, 0.9), (27.0, 19.2, 1.5, 2.2)]:
        ddx = dx - (px - cx)
        ddy = dy - (py - cy)
        ang = np.arctan2(ddy, ddx)
        rr = np.hypot(ddx * 1.25, ddy) + 0.55 * np.sin(2.0 * ang + ph + np.hypot(ddx, ddy) * 1.4)
        clouds |= rr < pr
    t_c = np.clip(0.25 + 0.85 * b + 0.12 * np.sin(xx * 1.3 + yy * 0.7), 0.0, 1.0)
    c_col = pick_arr(CLOUD_RAMP, t_c, bay, dither=0.7)
    clouds &= fill
    col[clouds] = c_col[clouds]

    # glint on the ocean upper-left
    for (gx, gy) in ((10, 7), (11, 7), (10, 8)):
        if fill[gy, gx] and not land[gy, gx] and not clouds[gy, gx]:
            col[gy, gx] = hexrgb("#dff6ff")
    # darken the deep terminator
    night = fill & (b < 0.16)
    col[night] = OCEAN_RAMP[0] * 0.75 + OCEAN_RAMP[1] * 0.25
    # faint rim light on the lower-right edge
    rim = fill & (r > R - 1.2) & (b < 0.12) & (dx > 0) & (dy > 0)
    col[rim] = np.where(bay[rim][:, None] < 0.5, OCEAN_RAMP[2], OCEAN_RAMP[1])

    rgba[fill, 0:3] = col[fill]
    rgba[fill, 3] = 255.0
    return rgba


def gen_planet_ringed():
    W, H = 40, 32
    cx, cy = 20.0, 15.0
    yy, xx = np.mgrid[0:H, 0:W]
    dx = xx + 0.5 - cx
    dy = yy + 0.5 - cy
    bay = BAYER4[yy % 4, xx % 4]
    rgba = new_canvas(W, H)

    # ---------------- ring geometry (tilted, rises to the right) -------------
    tr = math.radians(-14.0)
    cr, sr = math.cos(tr), math.sin(tr)
    ru = dx * cr + dy * sr
    rv = -dx * sr + dy * cr
    RA, RB = 19.3, 5.6
    rrho = np.sqrt((ru / RA) ** 2 + (rv / RB) ** 2)
    grad = np.hypot(ru / (RA ** 2), rv / (RB ** 2)) / np.maximum(rrho, 1e-6)
    dpx = (rrho - 1.0) / np.maximum(grad, 1e-6)   # signed px distance to outer ellipse
    # clamp the ends so the ring does not extend past the canvas
    in_x = (xx >= 0) & (xx < W)
    ring_ok = (rrho > 0.55) & in_x

    # main bright band: 2.7 px thick; inner faint band: 1.3 px thick
    main_band = ring_ok & (dpx >= -2.3) & (dpx <= 0.40)
    inner_band = ring_ok & (dpx >= -4.55) & (dpx <= -3.20)
    # taper the very ends of the ellipse so they read as thin ring tips
    end_taper = np.clip(1.0 - (np.abs(ru) / RA) ** 3 * 0.35, 0.0, 1.0)
    ring_mask = (main_band & (dpx >= -2.3 * end_taper + 0.0)) | inner_band

    ring_col = np.zeros((H, W, 3))
    # main band: inner edge orange -> gold -> cream -> white outer edge
    mramp = ramp(["#ff9a32", "#ffb347", "#ffc35a", "#ffe6a8", "#fff0c8", "#fffaf0"])
    tt = np.clip((dpx + 2.3) / 2.7, 0.0, 1.0)
    tt = np.clip(0.15 + 0.74 * tt + 0.20 * np.sin(ru * 1.15 + rv * 0.9 + 0.6), 0.0, 1.0)
    midx = np.clip(np.floor(tt * (len(mramp) - 1) + (bay - 0.5) * 0.9 + 0.5), 0, len(mramp) - 1).astype(int)
    ring_col[main_band] = mramp[midx][main_band]
    # inner faint band: violet-lavender
    iramp = ramp(["#5a3a94", "#8a5fc8", "#c09ae6", "#e6d0f6"])
    it = np.clip(0.20 + 0.55 * ((dpx + 4.55) / 1.35) + 0.25 * np.sin(ru * 0.9 - rv * 1.2), 0.0, 1.0)
    iidx = np.clip(np.floor(it * (len(iramp) - 1) + (bay - 0.5) * 0.9 + 0.5), 0, len(iramp) - 1).astype(int)
    ring_col[inner_band] = iramp[iidx][inner_band]

    # 1px dark outline around the ring bands
    grown = np.zeros_like(ring_mask)
    grown[1:, :] |= ring_mask[:-1, :]; grown[:-1, :] |= ring_mask[1:, :]
    grown[:, 1:] |= ring_mask[:, :-1]; grown[:, :-1] |= ring_mask[:, 1:]
    ring_ol = grown & ~ring_mask

    # ---------------- planet --------------------------------------------------
    PX, PY, PR = 0.0, 0.0, 9.4
    pdx = dx - PX
    pdy = dy - PY
    pr = np.hypot(pdx, pdy)
    pfill = pr <= PR
    pour = (pr <= PR + 1.25) & ~pfill
    nx, ny = pdx / PR, pdy / PR
    nz = np.sqrt(np.clip(1 - nx * nx - ny * ny, 0, 1))
    L = np.array([-0.50, -0.62, 0.60]); L = L / np.linalg.norm(L)
    b = np.clip(nx * L[0] + ny * L[1] + nz * L[2], 0, 1)

    # wavy warm gas bands
    wob = 0.95 * np.sin(pdx * 0.46 + 0.6) + 0.36 * np.sin(pdx * 0.98 + 2.0 + pdy * 0.25)
    bv = (pdy + 0.14 * pdx) + wob
    band1 = 0.5 + 0.5 * np.sin(bv * 1.18 + 0.35)
    band2 = 0.5 + 0.5 * np.sin(bv * 2.35 + 1.25)
    band_t = 0.62 * band1 + 0.38 * band2
    t_p = np.clip(0.02 + 0.80 * b + (band_t - 0.5) * 0.60, 0.0, 1.0)
    pcol = pick_arr(BH[2:], t_p, bay, dither=0.9)
    # small crisp specular highlight upper-left
    hl = pfill & ((((pdx + 3.0) / 2.3) ** 2 + ((pdy + 4.8) / 1.5) ** 2) < 1.0) & (b > 0.70)
    pcol[hl] = BH[np.clip((13 + (bay[hl] * 3.9).astype(int)), 0, len(BH) - 1)]
    # dark night side on the lower-right
    lown = pfill & (b < 0.15)
    maroon = np.array(hexrgb("#2a0f1e"))
    t_low = np.clip(b[lown] / 0.15, 0.0, 1.0)[:, None]
    pcol[lown] = maroon * (1 - t_low) + (BH[4] * 0.75 + BH[2] * 0.25) * t_low
    # faint warm rim light on the lower-right limb
    rim = pfill & (pr > PR - 1.1) & (pdx > 0) & (pdy > 0) & (b < 0.24) & (b >= 0.10)
    pcol[rim] = BH[6] * 0.7 + BH[3] * 0.3

    # small extra belt spot
    spot = pfill & ((((pdx - 3.4) / 2.2) ** 2 + ((pdy - 2.4) / 1.1) ** 2) < 1.0) & (b > 0.35)
    pcol[spot] = np.clip(pcol[spot] * 0.80 + BH[3] * 0.20, 0, 255)

    # ---------------- compose: back ring -> planet -> front ring ------------
    back = rv < 0
    violet_dim = np.array([60.0, 40.0, 112.0])
    back_col = np.clip(ring_col * 0.70 + violet_dim * 0.30, 0, 255)
    back_ol = ring_ol & back
    back_body = ring_mask & back
    stamp(rgba, back_ol, hexrgb(OUTLINE), 255)
    rgba[back_body, 0:3] = back_col[back_body]
    rgba[back_body, 3] = 255.0

    stamp(rgba, pour, hexrgb(OUTLINE), 255)
    rgba[pfill, 0:3] = pcol[pfill]
    rgba[pfill, 3] = 255.0

    front_ol = ring_ol & ~back
    front_body = ring_mask & ~back
    stamp(rgba, front_ol, hexrgb(OUTLINE), 255)
    rgba[front_body, 0:3] = ring_col[front_body]
    rgba[front_body, 3] = 255.0

    # ---------------- tiny moon upper-right --------------------------------
    mcx, mcy, mr = 35.6, 4.6, 1.75
    mdx = xx + 0.5 - mcx; mdy = yy + 0.5 - mcy
    mdist = np.hypot(mdx, mdy)
    mfill = mdist <= mr
    mout = (mdist <= mr + 0.95) & ~mfill
    mramp = ramp(["#6f5f95", "#a99cc4", "#d9cbe8", "#fff3d6"])
    mb = np.clip(0.62 - 0.50 * (mdx + mdy) / mr, 0, 1)
    midx = np.clip(np.floor(mb * (len(mramp) - 1) + (bay - 0.5) * 0.8 + 0.5), 0, len(mramp) - 1).astype(int)
    stamp(rgba, mout, hexrgb(OUTLINE), 255)
    rgba[mfill, 0:3] = mramp[midx][mfill]
    rgba[mfill, 3] = 255.0

    # ---------------- tiny background stars ---------------------------------
    for (sx, sy, col) in ((2, 9, "#8a55c8"), (3, 28, "#b06cf0"), (30, 2, "#a99cc4"),
                          (1, 3, "#ffe6a8"), (37, 24, "#e07bd8")):
        if rgba[sy, sx, 3] == 0:
            rgba[sy, sx, 0:3] = hexrgb(col)
            rgba[sy, sx, 3] = 255.0
    return rgba


def gen_planet_ice():
    W = H = 28
    cx = cy = 14.0
    R = 11.3
    yy, xx = np.mgrid[0:H, 0:W]
    dx = xx + 0.5 - cx
    dy = yy + 0.5 - cy
    r = np.hypot(dx, dy)
    bay = BAYER4[yy % 4, xx % 4]
    rgba = new_canvas(W, H)
    fill = r <= R
    outline = (r <= R + 1.3) & ~fill
    stamp(rgba, outline, hexrgb(OUTLINE), 255)

    nx, ny = dx / R, dy / R
    nz = np.sqrt(np.clip(1 - nx * nx - ny * ny, 0, 1))
    L = np.array([-0.50, -0.62, 0.60]); L = L / np.linalg.norm(L)
    b = nx * L[0] + ny * L[1] + nz * L[2]
    bl = np.clip(b, 0, 1)

    ice_planet = ramp(["#1d1b46", "#2a2f6a", "#34508e", "#3f78b0", "#56a4c8",
                       "#7fcbe0", "#b0e6f2", "#dcf7fd", "#ffffff"])
    vio_tint = ramp(["#2a1a52", "#3a2466", "#52328a", "#6b3fa0", "#8a55c8", "#b06cf0", "#d6b0ff"])

    # wavy icy bands with a violet bias on the right / lower side
    wob = 0.9 * np.sin(dx * 0.55 + 0.8) + 0.4 * np.sin(dx * 1.15 + 1.7)
    bv = (dy + wob) * 0.95
    band = 0.5 + 0.5 * np.sin(bv * 1.25 + 0.4) * np.cos(bv * 0.52 - 0.3)
    t_i = np.clip(0.02 + 0.86 * bl + 0.36 * (band - 0.45), 0.0, 1.0)
    col = pick_arr(ice_planet, t_i, bay, dither=0.9)
    # violet/blue-violet frost patches
    patch = (np.sin(dx * 0.62 - dy * 0.41 + 1.1) + np.sin(dy * 0.75 + dx * 0.2 + 0.2)) > 0.72
    pv_t = np.clip(0.10 + 0.95 * bl, 0.0, 1.0)
    pv = pick_arr(vio_tint, pv_t, bay, dither=0.85)
    col[patch & fill] = pv[patch & fill]

    # craters: (x, y, rx, ry) small elliptical impact basins
    for (px, py, rx, ry, ph) in [(9.2, 9.0, 2.0, 1.5, 0.2), (16.4, 14.2, 2.4, 1.7, 1.1),
                                 (10.4, 17.6, 1.6, 1.2, 2.0), (20.2, 20.6, 1.4, 1.1, 0.6)]:
        cdx = dx - (px - cx); cdy = dy - (py - cy)
        cdist = np.sqrt((cdx / rx) ** 2 + (cdy / ry) ** 2)
        inside = cdist < 0.78
        rim_in = (cdist >= 0.78) & (cdist < 1.25)
        # interior slightly darker, rim bright on lower-right, dark upper-left
        col[inside & fill] = np.clip(col[inside & fill] * 0.80, 0, 255)
        rim_lit = rim_in & fill & ((cdx / rx) * 0.5 + (cdy / ry) * 0.8 > -0.1)
        rim_shd = rim_in & fill & ~rim_lit
        col[rim_lit] = np.clip(col[rim_lit] * 1.18 + 18, 0, 255)
        col[rim_shd] = np.clip(col[rim_shd] * 0.72, 0, 255)

    # north polar frost cap
    cap = (ny < -0.72 + 0.06 * np.sin(xx * 1.1)) & (nz > 0)
    col[cap & fill] = np.clip(col[cap & fill] * 0.55 + 255 * 0.45, 0, 255)
    # glint
    for (gx, gy) in ((8, 6), (9, 5), (9, 6)):
        if fill[gy, gx]:
            col[gy, gx] = np.array([236, 251, 255])
    # night side
    night = fill & (b < 0.10)
    col[night] = ice_planet[0]
    # faint rim light lower-right
    rim_l = fill & (r > R - 1.1) & (b < 0.10) & (dx > 0) & (dy > 0)
    col[rim_l] = ice_planet[3]

    rgba[fill, 0:3] = col[fill]
    rgba[fill, 3] = 255.0
    return rgba


def gen_comet():
    W, H = 26, 12
    rgba = new_canvas(W, H)
    yy, xx = np.mgrid[0:H, 0:W]
    hcx, hcy = 6.0, 6.0
    dx = xx + 0.5 - hcx
    dy = yy + 0.5 - hcy
    r = np.hypot(dx, dy)
    head = r <= 2.95
    P = {
        "W": hexrgb("#ffffff"), "a": hexrgb("#c8f4ff"), "b": hexrgb("#6fd8f5"),
        "B": hexrgb("#2f8fd0"), "V": hexrgb("#5a3696"), "v": hexrgb("#b06cf0"),
        "p": hexrgb("#ffe6a8"), "o": hexrgb("#0a0714"),
    }
    _, ring = auto_outline(head, P["W"])
    # the tail exits on the right-hand side: drop the outline there
    ring[:, 9:] = False
    ring[9, :] = False
    rgba[ring, 0:3] = P["o"]
    rgba[ring, 3] = 255.0
    # hand-shaded icy head, lit from the upper-left
    head_rows = {
        3: {4: "a", 5: "a", 6: "a", 7: "b"},
        4: {3: "a", 4: "W", 5: "W", 6: "a", 7: "a", 8: "b"},
        5: {3: "b", 4: "a", 5: "W", 6: "W", 7: "a", 8: "b"},
        6: {3: "b", 4: "a", 5: "a", 6: "a", 7: "b", 8: "b"},
        7: {3: "B", 4: "b", 5: "b", 6: "b", 7: "B", 8: "B"},
        8: {4: "B", 5: "B", 6: "B", 7: "B"},
    }
    for y, cols in head_rows.items():
        for x, ch in cols.items():
            rgba[y, x, 0:3] = P[ch]
            rgba[y, x, 3] = 255.0

    # broken icy tail streaks: white-cyan near the head -> blue -> violet tips
    streaks = {
        2: [(15, "a"), (19, "b")],
        3: [(11, "a"), (12, "b"), (13, "b"), (16, "b"), (17, "b"), (20, "v"), (21, "V")],
        4: [(9, "a"), (10, "a"), (11, "W"), (12, "a"), (13, "a"), (14, "b"), (15, "b"), (16, "b"),
            (18, "b"), (19, "B"), (20, "B"), (22, "v"), (23, "v"), (24, "V")],
        5: [(9, "a"), (10, "a"), (11, "a"), (12, "b"), (13, "b"), (14, "b"), (16, "b"), (17, "B"),
            (18, "B"), (20, "B"), (21, "v"), (22, "v"), (23, "V"), (24, "V"), (25, "V")],
        6: [(9, "b"), (10, "a"), (11, "b"), (12, "b"), (13, "b"), (15, "b"), (16, "B"), (17, "B"),
            (19, "B"), (20, "v"), (21, "v"), (22, "V"), (23, "V")],
        7: [(9, "b"), (10, "b"), (11, "b"), (12, "B"), (14, "B"), (15, "B"), (17, "B"), (18, "V"),
            (19, "V"), (20, "v"), (21, "V")],
        8: [(9, "B"), (10, "B"), (12, "B"), (13, "V"), (15, "v"), (16, "V")],
        9: [(13, "V"), (14, "v"), (19, "V")],
    }
    for y, items in streaks.items():
        for x, ch in items:
            if 0 <= x < W and 0 <= y < H:
                rgba[y, x, 0:3] = P[ch]
                rgba[y, x, 3] = 255.0
    return rgba


ASTEROID_PAL = {
    "a": "#1a1530", "b": "#282142", "c": "#3a305a", "d": "#514576", "e": "#6d5d94",
    "f": "#8d7ab3", "g": "#b4a2d2", "h": "#ded2f0",
}
ASTEROID_ART = {
    # 10x10 art -> 12x12 png
    "asteroid_a": [
        "..hffe....",
        ".hggffed..",
        "hggffedc..",
        "hgffedcba.",
        "gfedaaaed.",
        "gfedaaabba",
        "fedccbbbba",
        ".edcbbba..",
        "..dcbbba..",
        "...ccba...",
    ],
    # 14x14 art -> 16x16 png
    "asteroid_b": [
        "..............",
        ".....hfffe....",
        "...hhggffed...",
        "..hgggffedcc..",
        ".hggfffedccb..",
        "hggfffeaaadcb.",
        "hggfffeaaaecb.",
        "hggffedeeeccb.",
        "hggfedccbbccb.",
        ".gfedcbbbbbba.",
        "..fedcbbbbba..",
        "...edcbbbba...",
        "....dcbbba....",
        ".....ccba.....",
    ],
    # 18x16 art -> 20x18 png
    "asteroid_c": [
        ".......hffffe.....",
        "....hhgggfffed....",
        "..hhggggffffedcc..",
        ".hggggfffffeedccb.",
        "hggggfffffeedcccb.",
        "hgggffffeedcccbbba",
        "hgggfffeeddaaaeccb",
        "hggfffeeeddaaaeccb",
        "hggffeedccdaaaecbb",
        "ggffeedccbdeeedcbb",
        "gffeedccbaaeddcba.",
        ".ffeddccbaabbccba.",
        "..ffedccbaabbcba..",
        "....edcbbaabcba...",
        "......dcbbbba.....",
        "........ccb.......",
    ],
}


def gen_asteroid_ascii(name, rows, pal):
    # hand-drawn pixel art + auto 1px outline in OUTLINE
    ah, aw = len(rows), len(rows[0])
    W, H = aw + 2, ah + 2
    for i, r in enumerate(rows):
        assert len(r) == aw, (name, i, len(r), r)
    out = [["."] * W for _ in range(H)]
    for y in range(ah):
        for x in range(aw):
            out[y + 1][x + 1] = rows[y][x]

    def is_body(ch):
        return ch not in (".", "o")

    add = []
    for y in range(H):
        for x in range(W):
            if out[y][x] == ".":
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < W and 0 <= ny < H and is_body(out[ny][nx]):
                        add.append((x, y))
                        break
    for x, y in add:
        out[y][x] = "o"
    rgba = new_canvas(W, H)
    for y in range(H):
        for x in range(W):
            ch = out[y][x]
            if ch == ".":
                continue
            col = hexrgb(OUTLINE) if ch == "o" else hexrgb(pal[ch])
            rgba[y, x, 0:3] = col
            rgba[y, x, 3] = 255.0
    return rgba


def gen_nebula(seed, variant="a"):
    W, H = 256, 144
    yy, xx = np.mgrid[0:H, 0:W]

    def value_noise(scale, rng_):
        gw = int(W / scale) + 3
        gh = int(H / scale) + 3
        g = rng_.uniform(0.0, 1.0, size=(gh, gw))
        fx = xx / scale
        fy = yy / scale
        ix = fx.astype(int); iy = fy.astype(int)
        tx = fx - ix; ty = fy - iy
        tx = tx * tx * (3 - 2 * tx); ty = ty * ty * (3 - 2 * ty)
        return (g[iy, ix] * (1 - tx) + g[iy, ix + 1] * tx) * (1 - ty) + \
               (g[iy + 1, ix] * (1 - tx) + g[iy + 1, ix + 1] * tx) * ty

    def fbm(scale, octaves, seed_, gain=0.5, spread=0.5):
        r2 = np.random.default_rng(seed_)
        acc = np.zeros((H, W)); amp = 1.0; norm = 0.0; sc = scale
        for _ in range(octaves):
            acc += amp * value_noise(sc, r2)
            norm += amp
            amp *= gain
            sc = max(3.0, sc * spread)
        return acc / norm

    def resample(base, wx, wy):
        sx = np.clip(xx + wx, 0, W - 1.001)
        sy = np.clip(yy + wy, 0, H - 1.001)
        ix = sx.astype(int); iy = sy.astype(int)
        tx = sx - ix; ty = sy - iy
        return (base[iy, ix] * (1 - tx) + base[iy, ix + 1] * tx) * (1 - ty) + \
               (base[iy + 1, ix] * (1 - tx) + base[iy + 1, ix + 1] * tx) * ty

    # domain-warped fractal clouds (big soft masses + soft filaments)
    warp_x = (fbm(58, 3, seed + 11) - 0.5) * 62.0
    warp_y = (fbm(50, 3, seed + 12) - 0.5) * 46.0
    n_big = resample(fbm(56, 3, seed + 1, gain=0.45), warp_x, warp_y)
    n_mid = resample(fbm(24, 3, seed + 2, gain=0.5), warp_x * 0.7, warp_y * 0.7)
    n_fil = resample(fbm(32, 2, seed + 3, gain=0.5), warp_y * 0.8, warp_x * 0.8)
    ridge = np.clip(1.0 - np.abs(2.0 * n_fil - 1.0) * 1.75, 0.0, 1.0)   # bright filaments
    n_hue = resample(fbm(64, 3, seed + 4, gain=0.5), warp_x * 0.45, warp_y * 0.45)
    if variant == "a":
        raw = 0.64 * n_big + 0.24 * n_mid + 0.23 * ridge - 0.545
    else:
        raw = 0.60 * n_big + 0.22 * n_mid + 0.29 * ridge - 0.555
    dens = np.clip((raw + 0.145) * 2.55, 0.0, 1.0)

    # window: fades to zero toward all four borders and toward the corners
    bx = np.minimum(xx, W - 1 - xx).astype(float)
    by = np.minimum(yy, H - 1 - yy).astype(float)
    wx = smoothstep(4.0, 34.0, bx)
    wy = smoothstep(3.0, 26.0, by)
    u = (xx - (W - 1) / 2.0) / (W / 2.0)
    v = (yy - (H - 1) / 2.0) / (H / 2.0)
    ell = smoothstep(1.24, 0.58, np.sqrt((u * 0.97) ** 2 + (v * 0.95) ** 2))
    win = wx * wy * ell
    dens *= win

    if variant == "a":
        pal = ramp(["#0d1040", "#161a66", "#21268c", "#2e2eb4", "#3c36cc", "#4d3cd4",
                    "#6240d0", "#7748d8", "#8d56e2", "#a366ec", "#b878f2", "#d08cf2",
                    "#ea9ef2", "#ffc4f8"])
        ct = np.clip(0.02 + 0.66 * dens + (n_hue - 0.5) * 0.74, 0.0, 1.0)
    else:
        pal = ramp(["#220e3a", "#3a1258", "#551a74", "#70248c", "#8c2e9e", "#aa3aaa",
                    "#c548b0", "#dd5cb8", "#ee76c4", "#f892d0", "#ffa8d8", "#ffb89a",
                    "#ffc35a", "#ffe6a8"])
        ct = np.clip(0.02 + 0.66 * dens + (n_hue - 0.5) * 0.74, 0.0, 1.0)

    bay = BAYER4[yy % 4, xx % 4]
    bay2 = BAYER4[(yy + 2) % 4, (xx + 1) % 4]

    # ordered-dither colour ramp
    cidx = np.floor(ct * (len(pal) - 1) + (bay - 0.5) * 1.25 + 0.5)
    cidx = np.clip(cidx, 0, len(pal) - 1).astype(int)
    col = pal[cidx]

    # alpha tiers with ordered dithering at tier boundaries (pixel clusters)
    step = 40.0
    vq = np.power(np.clip(dens, 0, 1), 0.82) * 238.0 / step
    lo = np.floor(vq)
    frac = vq - lo
    lvl = lo + (frac > (bay2 * 0.80 + 0.07))
    aq = np.clip(lvl * step, 0.0, 238.0)
    aq = np.where(dens < 0.04, 0.0, aq)
    aq = np.clip(aq, 0.0, 238.0)

    out = np.zeros((H, W, 4), dtype=np.float64)
    out[:, :, 0:3] = col
    out[:, :, 3] = aq
    # sparse stardust pixels inside the densest clouds (tiny 1px accents)
    rng = np.random.default_rng(seed + 99)
    cand = np.argwhere(dens > 0.62)
    if len(cand):
        pick = cand[rng.choice(len(cand), size=min(14, len(cand)), replace=False)]
        for (py, px) in pick:
            out[py, px, 0:3] = np.array(hexrgb("#fff3d6") if variant == "a" else hexrgb("#ffe6a8"))
            if not (variant == "a" and rng.uniform() < 0.35):
                out[py, px, 3] = 238.0
            else:
                out[py, px, 0:3] = np.array(hexrgb("#ffd6f4"))
                out[py, px, 3] = 238.0
    # hard guarantee: border pixels are fully transparent
    out[0, :, 3] = 0; out[-1, :, 3] = 0; out[:, 0, 3] = 0; out[:, -1, 3] = 0
    return out


def gen_sparkle():
    W = H = 11
    rgba = new_canvas(W, H)
    P = {
        "W": hexrgb("#fffaf2"), "a": hexrgb("#ffe6a8"), "p": hexrgb("#ffc35a"),
        "m": hexrgb("#e07bd8"), "c": hexrgb("#b06cf0"), "d": hexrgb("#8a55c8"),
    }
    rows = [
        ".....p.....",
        ".....p.....",
        ".....a.....",
        "..c..a..c..",
        "....aWa....",
        "cmaWWWWWamc",
        "....aWa....",
        "..c..a..c..",
        ".....a.....",
        ".....p.....",
        ".....p.....",
    ]
    # soften outer horizontal tips to violet and diagonal sparks to pink
    rows[5] = "dmaWWWWWamd"
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch == ".":
                continue
            rgba[y, x, 0:3] = P[ch]
            rgba[y, x, 3] = 255.0
    return rgba


def gen_logo():
    W = H = 32
    yy, xx = np.mgrid[0:H, 0:W]
    rgba = new_canvas(W, H)
    # rounded square mask (radius 6)
    def rrect_dist(x, y, x0, y0, x1, y1, rad):
        px = np.clip(x + 0.5, x0 + rad, x1 - rad)
        py = np.clip(y + 0.5, y0 + rad, y1 - rad)
        # inside test for rounded rect: distance from clamped inner rect corner
        cx_ = np.clip(x + 0.5, x0 + rad, x1 - rad)
        cy_ = np.clip(y + 0.5, y0 + rad, y1 - rad)
        d = np.hypot(x + 0.5 - cx_, y + 0.5 - cy_)
        inside_box = (x + 0.5 >= x0) & (x + 0.5 <= x1) & (y + 0.5 >= y0) & (y + 0.5 <= y1)
        return np.where(inside_box, d, 99.0)

    d_outer = rrect_dist(xx, yy, 0.5, 0.5, 31.5, 31.5, 6.0)
    d_inner = rrect_dist(xx, yy, 2.0, 2.0, 30.0, 30.0, 4.6)
    mask_outer = d_outer <= 5.99
    mask_border = mask_outer & (d_inner > 4.99)
    mask_fill = d_inner <= 4.99
    bay = BAYER4[yy % 4, xx % 4]

    # fill: dithered indigo gradient
    t = np.clip((yy + 0.5) / 32.0 * 0.75 + (xx + 0.5) / 32.0 * 0.35, 0, 1)
    fill_ramp = ramp(["#0b0818", "#100c22", "#15102c", "#1b1533", "#221a40"])
    fcol = pick_arr(fill_ramp, np.clip(0.15 + t * 0.8, 0, 1), bay, dither=0.9)
    rgba[mask_fill, 0:3] = fcol[mask_fill]
    rgba[mask_fill, 3] = 255.0

    # faint violet swirl glow inside the tile before the black hole
    glow = np.exp(-(((xx - 16) / 12.5) ** 2 + ((yy - 17.5) / 6.5) ** 2)) * mask_fill
    gsel = (glow > 0.30) & (bay < (glow - 0.22) * 1.2)
    rgba[gsel, 0:3] = ramp(["#1c1438", "#2a1a4e", "#3a2466", "#48307e"])[
        np.clip(((glow[gsel] - 0.3) * 6).astype(int), 0, 3)]
    rgba[gsel, 3] = 255.0

    # border: violet with light from upper-left
    light = np.clip(1.0 - ((xx + yy) / 62.0), 0, 1)   # 1 at top-left, 0 bottom-right
    bramp = ramp(["#3a2466", "#52328a", "#6b3fa0", "#8a55c8", "#b06cf0", "#e07bd8"])
    bt = np.clip(0.10 + light * 0.95 + 0.15 * np.sin((xx - yy) * 0.55), 0.0, 1.0)
    bidx = np.clip(np.floor(bt * (len(bramp) - 1) + (bay - 0.5) * 0.7 + 0.5), 0, len(bramp) - 1).astype(int)
    rgba[mask_border, 0:3] = bramp[bidx][mask_border]
    rgba[mask_border, 3] = 255.0
    # dark inner line between border and fill
    inner_line = mask_outer & ~mask_fill & (d_inner <= 5.6) & ~mask_border
    # (mask_border already ends at d_inner<=4.99, so nothing extra needed)

    # mini black hole composited inside
    bh = render_blackhole(32, 32, 16.0, 17.5, rs=5.3, a=12.6, b=3.15, tilt_deg=11.0, seed=11)
    # clip the black hole layer to the inner fill
    bh_a = bh[:, :, 3]
    inside = mask_fill & (bh_a > 0)
    rgba[inside, 0:3] = bh[inside, 0:3]
    rgba[inside, 3] = 255.0
    # tiny sparkle top-right and bottom-left
    for (sx, sy) in ((26, 5), (5, 26), (27, 26)):
        if mask_outer[sy, sx]:
            rgba[sy, sx, 0:3] = P_SPARK[(sx + sy) % len(P_SPARK)]
            rgba[sy, sx, 3] = 255.0
    return rgba


P_SPARK = [hexrgb("#ffe6a8"), hexrgb("#fffaf0"), hexrgb("#e07bd8"), hexrgb("#b06cf0")]


def gen_cursor():
    W, H = 12, 16
    rgba = new_canvas(W, H)
    P = {
        "o": hexrgb("#0a0714"), "W": hexrgb("#fffaf0"), "w": hexrgb("#f4e9dc"),
        "l": hexrgb("#b9a8dc"), "v": hexrgb("#8a55c8"), "p": hexrgb("#ffc35a"),
    }
    rows = [
        "o...........",
        "oo..........",
        "oWo.........",
        "oWwo........",
        "oWwlo.......",
        "oWwwlo......",
        "oWwwwlo.....",
        "oWwwwwlo....",
        "oWwwwwwlo...",
        "oWwwwwwwlo..",
        "oWwwwwwwwlo.",
        "oWwwwwwwwwlo",
        "oWwwwwwooooo",
        "oWwwowwo....",
        "oo..owwo....",
        "....owwo....",
    ]
    for y, row in enumerate(rows):
        assert len(row) == W, (y, row)
        for x, ch in enumerate(row):
            if ch == ".":
                continue
            rgba[y, x, 0:3] = P[ch]
            rgba[y, x, 3] = 255.0
    return rgba


# ==========================================================================
# 3. APPLICATION ICONS (crisp 64x64 composition, nearest-neighbour upscale)
# ==========================================================================
def gen_app_icon_64():
    W = H = 64
    yy, xx = np.mgrid[0:H, 0:W]
    rgba = new_canvas(W, H)
    bay = BAYER4[yy % 4, xx % 4]

    def rr_inside(x, y, x0, y0, x1, y1, rad):
        cx_ = np.clip(x + 0.5, x0 + rad, x1 - rad)
        cy_ = np.clip(y + 0.5, y0 + rad, y1 - rad)
        d = np.hypot(x + 0.5 - cx_, y + 0.5 - cy_)
        inside_box = (x + 0.5 >= x0) & (x + 0.5 <= x1) & (y + 0.5 >= y0) & (y + 0.5 <= y1)
        return np.where(inside_box, d, 99.0)

    d_outer = rr_inside(xx, yy, 1.0, 1.0, 63.0, 63.0, 12.0)
    d_inner = rr_inside(xx, yy, 4.0, 4.0, 60.0, 60.0, 9.5)
    mask_outer = d_outer <= 11.99
    mask_border = mask_outer & (d_inner > 9.99)
    mask_fill = d_inner <= 9.99

    # deep indigo fill with soft violet nebula glow + dither
    t = np.clip((yy + 0.5) / 64.0 * 0.7 + (xx + 0.5) / 64.0 * 0.3, 0, 1)
    fill_ramp = ramp(["#080611", "#0c0918", "#110d24", "#16112e", "#1b1533", "#221a40"])
    fcol = pick_arr(fill_ramp, np.clip(0.25 + t * 0.75, 0, 1), bay, dither=0.95)
    rgba[mask_fill, 0:3] = fcol[mask_fill]
    rgba[mask_fill, 3] = 255.0
    # nebula glow blobs (violet top-left, magenta bottom-right, blue top-right)
    def blob(cx_, cy_, sx_, sy_, strength):
        return np.exp(-(((xx - cx_) / sx_) ** 2 + ((yy - cy_) / sy_) ** 2)) * strength
    gl = blob(20, 18, 20, 13, 1.0) + blob(46, 48, 18, 11, 0.75) * 0.8 + blob(48, 14, 14, 10, 0.6) * 0.55
    gt = np.clip(gl - 0.16 + (bay - 0.5) * 0.5, 0, 1) * 1.3
    neb = pick_arr(ramp(["#14103a", "#1e1a5a", "#2c2a86", "#3f2f9a", "#5638b8", "#6b3fa0", "#8a55c8"]),
                   np.clip(gt, 0, 1), bay, dither=1.0)
    sel = mask_fill & (gl > 0.20) & (bay < np.clip((gl - 0.14) * 1.35, 0, 0.92))
    rgba[sel, 0:3] = neb[sel]
    rgba[sel, 3] = 255.0

    # border gradient: bright violet/pink top-left -> deep purple bottom-right
    light = np.clip(1.0 - ((xx + yy) / 126.0), 0, 1)
    bramp = ramp(["#2a1a4e", "#3a2466", "#52328a", "#6b3fa0", "#8a55c8", "#b06cf0", "#d98af5", "#ffb6ec"])
    bt = np.clip(0.08 + light * 1.02 + 0.12 * np.sin((xx - yy) * 0.30), 0.0, 1.0)
    bidx = np.clip(np.floor(bt * (len(bramp) - 1) + (bay - 0.5) * 0.8 + 0.5), 0, len(bramp) - 1).astype(int)
    rgba[mask_border, 0:3] = bramp[bidx][mask_border]
    rgba[mask_border, 3] = 255.0
    # dark thin inner line for definition
    line = mask_outer & ~mask_fill & (d_inner <= 10.8) & ~mask_border

    # stars
    rng = np.random.default_rng(4242)
    star_cols = [hexrgb("#a99cc4"), hexrgb("#ffe6a8"), hexrgb("#b06cf0"), hexrgb("#e07bd8"), hexrgb("#fffaf0")]
    placed = 0
    while placed < 16:
        sx = int(rng.integers(7, 57)); sy = int(rng.integers(7, 57))
        if not mask_fill[sy, sx] or gl[sy, sx] > 0.35:
            continue
        if rgba[sy, sx, 3] > 0 and not np.array_equal(rgba[sy, sx, 0:3], fcol[sy, sx]):
            continue
        rgba[sy, sx, 0:3] = star_cols[placed % len(star_cols)]
        rgba[sy, sx, 3] = 255.0
        placed += 1

    # hero black hole
    bh = render_blackhole(64, 64, 32.0, 33.0, rs=8.6, a=28.0, b=6.0, tilt_deg=11.0, seed=21)
    inside = mask_fill & (bh[:, :, 3] > 0)
    rgba[inside, 0:3] = bh[inside, 0:3]
    rgba[inside, 3] = 255.0

    # hand-placed sparkles (4-point)
    def star(x, y, lv, lh, warm=True):
        if not mask_fill[y, x]:
            return
        cols = ([hexrgb("#8a55c8"), hexrgb("#b06cf0"), hexrgb("#e6d4ff"), hexrgb("#fffaf0")] if not warm
                else [hexrgb("#ff8a2a"), hexrgb("#ffc35a"), hexrgb("#ffe6a8"), hexrgb("#fffaf0")])
        for i in range(1, max(lv, lh) + 1):
            c = cols[min(i, len(cols) - 1)]
            if i <= lv:
                for p_ in ((x, y - i), (x, y + i)):
                    if 0 <= p_[0] < W and 0 <= p_[1] < H and mask_fill[p_[1], p_[0]]:
                        rgba[p_[1], p_[0], 0:3] = cols[len(cols) - 1 - min(i, len(cols) - 1)] if i == 1 else c
                        rgba[p_[1], p_[0], 3] = 255.0
            if i <= lh:
                for p_ in ((x - i, y), (x + i, y)):
                    if 0 <= p_[0] < W and 0 <= p_[1] < H and mask_fill[p_[1], p_[0]]:
                        rgba[p_[1], p_[0], 0:3] = c
                        rgba[p_[1], p_[0], 3] = 255.0
        rgba[y, x, 0:3] = hexrgb("#fffaf0"); rgba[y, x, 3] = 255.0

    star(51, 13, 3, 2, warm=True)
    star(12, 48, 2, 2, warm=False)
    star(54, 50, 1, 1, warm=True)
    return rgba


def upscale_nearest(arr, size):
    im = Image.fromarray(np.clip(np.rint(arr), 0, 255).astype(np.uint8), "RGBA")
    return im.resize((size, size), Image.NEAREST)


# ==========================================================================
# 4. ICONS (16x16 PNG: 14x14 pixel matrix + 1px dark outline)
# ==========================================================================
ICON_PAL = {
    "o": hexrgb(OUTLINE),
    "w": hexrgb("#f4e9dc"),   # cream paper / pale text
    "W": hexrgb("#fffaf2"),   # white highlight
    "p": hexrgb("#ffe0a0"),   # light peach / gold
    "P": hexrgb("#ff8a2a"),   # orange
    "q": hexrgb("#c9511c"),   # deep orange / rust
    "Q": hexrgb("#5a2030"),   # dark maroon shade
    "l": hexrgb("#d6c8f5"),   # light lavender
    "L": hexrgb("#9a86c8"),   # mid lavender
    "v": hexrgb("#b06cf0"),   # violet
    "V": hexrgb("#6b3fa0"),   # deep violet
    "m": hexrgb("#f09ae0"),   # pink
    "M": hexrgb("#b85ab8"),   # deep magenta
    "d": hexrgb("#2a1a52"),   # dark panel fill
    "b": hexrgb("#8fdcf5"),   # cyan
    "B": hexrgb("#3a7fc4"),   # blue
    "g": hexrgb("#8fdc9a"),   # green
    "G": hexrgb("#4a9460"),   # deep green
}

ICON_ASCII = {
    # ------------------------------------------------------------------ note
    "note": [
        "..............",
        "..wwwwwwwwwp..",
        "..wwwwwwwwpP..",
        "..wwwwwwwpPp..",
        "..wwwwwwwwww..",
        "..PPPPPPPwww..",
        "..wwwwwwwwww..",
        "..PPPPPPwwww..",
        "..wwwwwwwwww..",
        "..PPPPPPPwww..",
        "..wwwwwwwwww..",
        "..PPPwwwwwww..",
        "..wwwwwwwwww..",
        "..............",
    ],
    # --------------------------------------------------------------- journal
    "journal": [
        "..............",
        "..............",
        "..wwwwLLwwww..",
        ".wwwwwLLwwwww.",
        ".wVVVwLLwVVVw.",
        ".wwwwwLLwwwww.",
        ".wVVVwLLwVVVw.",
        ".wwwwwLLwwwww.",
        ".wVVVwLLwwwww.",
        ".wwwwwLLwVVVw.",
        ".wwwwwLLwwwww.",
        ".lllllmmlllll.",
        "......mm......",
        ".....m..m.....",
    ],
    # ------------------------------------------------------------------ plan
    "plan": [
        "..............",
        "..pppppppppp..",
        ".pPppppppppPp.",
        ".PwwwwwwwwwwP.",
        ".PwVVVVVVVwwP.",
        ".PwwwwwwwwwwP.",
        ".PwVVVVVVwwwP.",
        ".PwwwwwwwwwwP.",
        ".PwVVVVVVVVwP.",
        ".PwwwwwwwwwwP.",
        ".PwwwwwwwwwwP.",
        ".pPppppppppPp.",
        "..PPPPPPPPPP..",
        "..............",
    ],
    # ------------------------------------------------------------------ task
    "task": [
        "..............",
        "..............",
        "..vvvvvvvvvv..",
        "..vddddddddv..",
        "..vddddddddv..",
        "..vddddddppv..",
        "..vdddddppdv..",
        "..vdppdppddv..",
        "..vddppddddv..",
        "..vddddddddv..",
        "..vddddddddv..",
        "..vvvvvvvvvv..",
        "..............",
        "..............",
    ],
    # ----------------------------------------------------------------- event
    "event": [
        "..............",
        "...ww....ww...",
        ".pppppppppppp.",
        ".PPPPPPPPPPPP.",
        ".wwwwwwwwwwww.",
        ".wVVwVVwVVwVV.",
        ".wVVwVVwVVwVV.",
        ".wVVwVVwwwpww.",
        ".wVVwVVwwpWpw.",
        ".wVVwVVwpWWWp.",
        ".wVVwVVwwpWpw.",
        ".wVVwVVwwwpww.",
        ".wwwwwwwwwwww.",
        "..............",
    ],
    # ----------------------------------------------------------------- diary
    "diary": [
        "..............",
        ".vvvvvvvvvvvv.",
        ".Vmmmmmmmmmmw.",
        ".Vmmppmmppmmw.",
        ".Vmmppppppmmw.",
        ".Vmmmppppmmw..",
        ".Vmmmmppmmmmw.",
        ".Vmmmmmmmmmmw.",
        ".Vmmmmmmmmmmw.",
        ".Vmmmmmmmmmmw.",
        ".VMMMMMMMMMMw.",
        ".vvvvvvvvvvvv.",
        "........pp....",
        "........p.p...",
    ],
    # ------------------------------------------------------------- knowledge
    "knowledge": [
        "..............",
        "......pp......",
        "....pppppp....",
        "...pWWppppp...",
        "...pWpppppp...",
        "...pppppppp...",
        "....pppppp....",
        ".....pppp.....",
        ".....pppp.....",
        "....llllll....",
        "....lLLLLl....",
        ".....LLLL.....",
        "......LL......",
        "..............",
    ],
    # ------------------------------------------------------------------ list
    "list": [
        "..............",
        "..............",
        "..pp..wwwwww..",
        "..pp..wwwwww..",
        "..............",
        "..............",
        "..vv..llllll..",
        "..vv..llllll..",
        "..............",
        "..............",
        "..pp..wwwwww..",
        "..pp..wwwwww..",
        "..............",
        "..............",
    ],
    # -------------------------------------------------------------- calendar
    "calendar": [
        "..............",
        "...ww....ww...",
        ".pppppppppppp.",
        ".PPPPPPPPPPPP.",
        ".wwwwwwwwwwww.",
        ".wVVwVVwVVwVV.",
        ".wVVwVVwVVwVV.",
        ".wwwwwwwwwwww.",
        ".wVVwVVwVVwVV.",
        ".wVVwVVwVVwVV.",
        ".wwwwwwwwwwww.",
        ".wVVwVVwVVwVV.",
        ".wVVwVVwVVwVV.",
        "..............",
    ],
    # ----------------------------------------------------------------- tasks
    "tasks": [
        "..............",
        ".....llll.....",
        ".llllllllllll.",
        ".lwwwwPPwwwwl.",
        ".lwPPPPwVVVVl.",
        ".lwwPPwwVVVVl.",
        ".lwwwwPPwwwwl.",
        ".lwPPPPwVVVVl.",
        ".lwwPPwwVVVVl.",
        ".lwwwwPPwwwwl.",
        ".lwPPPPwVVVVl.",
        ".lwwPPwwVVVVl.",
        ".llllllllllll.",
        "..............",
    ],
    # ------------------------------------------------------------- universes
    "universes": [
        "..............",
        "..............",
        ".....vvmv.....",
        "...vv....vv...",
        "..v...pp...v..",
        ".vv..pWWp..vV.",
        ".v..pWWWWp..V.",
        ".v..pWWWWp..V.",
        ".vv..pWWp..vV.",
        "..v...pp...v..",
        "...vv....VV...",
        ".....vvvv.....",
        "..............",
        "..............",
    ],
    # ----------------------------------------------------------------- clock
    "volume": [
        "..............",
        "..............",
        ".....ll.......",
        "....lll...p...",
        "...llll....p..",
        ".llllll.p..p..",
        ".llllll..p.p..",
        ".llllll..p.p..",
        ".llllll.p..p..",
        "...llll....p..",
        "....lll...p...",
        ".....ll.......",
        "..............",
        "..............",
    ],
    "mute": [
        "..............",
        "..............",
        ".....ll.......",
        "....lll.......",
        "...llll.mm..mm",
        ".llllll..mmmm.",
        ".llllll...mm..",
        ".llllll...mm..",
        ".llllll..mmmm.",
        "...llll.mm..mm",
        "....lll.......",
        ".....ll.......",
        "..............",
        "..............",
    ],
    # ---------------------------------------------------------------- palette
    "palette": [
        "..............",
        "..............",
        "....llllll....",
        "..llmmllppll..",
        ".lllmmllpplll.",
        ".llllllllbbll.",
        ".lvvlllllbbll.",
        ".lvvlllllllll.",
        ".lllllll---ll.",
        ".llllll-----l.",
        ".lllllll---ll.",
        "..llllllllll..",
        "....llllll....",
        "..............",
    ],
    # ------------------------------------------------------------------ edit
    "edit": [
        "..............",
        "..............",
        "..........mm..",
        ".........mm...",
        "........ll....",
        ".......pP.....",
        "......pP......",
        ".....pP.......",
        "....pP........",
        "...pP.........",
        "..ww..........",
        ".VV...........",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------- eye
    "eye": [
        "..............",
        "..............",
        "..............",
        ".....wwww.....",
        "...wwbbbbww...",
        "..wwbbbbbbww..",
        "..wwbWVVVbww..",
        "..wwbVVVVbww..",
        "..wwbbbbbbww..",
        "...wwbbbbww...",
        ".....wwww.....",
        "..............",
        "..............",
        "..............",
    ],
    # ----------------------------------------------------------------- trash
    "trash": [
        "..............",
        ".....llll.....",
        ".llllllllllll.",
        ".vvvvvvvvvvvv.",
        "..llllllllll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..llVlVVlVll..",
        "..LLLLLLLLLL..",
        "..............",
    ],
    # ------------------------------------------------------------------ plus
    "plus": [
        "..............",
        ".....Wppp.....",
        ".....pppp.....",
        ".....pppp.....",
        ".....pppp.....",
        ".WppppppppppP.",
        ".ppppppppppPP.",
        ".ppppppppppPP.",
        ".PpppppppppPP.",
        ".....pppp.....",
        ".....pppp.....",
        ".....pppp.....",
        ".....pppP.....",
        "..............",
    ],
    # ----------------------------------------------------------------- close
    "close": [
        "..............",
        "..............",
        "..............",
        "..mm......mm..",
        "...mm....mm...",
        "....mm..mm....",
        ".....mmmm.....",
        ".....mmmm.....",
        "....mm..mm....",
        "...mm....mm...",
        "..mm......mm..",
        "..............",
        "..............",
        "..............",
    ],
    # -------------------------------------------------------------- minimize
    "minimize": [
        "..............",
        "..............",
        "..............",
        "..............",
        "..............",
        "..............",
        "..llllllllll..",
        "..llllllllll..",
        "..............",
        "..............",
        "..............",
        "..............",
        "..............",
        "..............",
    ],
    # -------------------------------------------------------------- maximize
    "maximize": [
        "..............",
        "..............",
        "..llllllllll..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..l--------l..",
        "..llllllllll..",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------ prev
    "prev": [
        "..............",
        "..............",
        "........ll....",
        ".......ll.....",
        "......ll......",
        ".....ll.......",
        "....ll........",
        "....ll........",
        ".....ll.......",
        "......ll......",
        ".......ll.....",
        "........ll....",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------ next
    "next": [
        "..............",
        "..............",
        "....ll........",
        ".....ll.......",
        "......ll......",
        ".......ll.....",
        "........ll....",
        "........ll....",
        ".......ll.....",
        "......ll......",
        ".....ll.......",
        "....ll........",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------ back
    "back": [
        "..............",
        "..............",
        ".......pp.....",
        "......pp......",
        ".....pp.......",
        "....pp........",
        "...pppppppppp.",
        "...pppppppppp.",
        "....pp........",
        ".....pp.......",
        "......pp......",
        ".......pp.....",
        "..............",
        "..............",
    ],
    # ----------------------------------------------------------------- check
    "check": [
        "..............",
        "..............",
        "..............",
        "..........pp..",
        ".........pp...",
        "........pp....",
        ".......pp.....",
        "..pp..pp......",
        "...pppp.......",
        "....pp........",
        "..............",
        "..............",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------ star
    "star": [
        "..............",
        "......PP......",
        "......pp......",
        "......pp......",
        "....P.pp.P....",
        ".....pppp.....",
        ".PPppWWWWppPP.",
        ".PPppWWWWppPP.",
        ".....pppp.....",
        "....P.pp.P....",
        "......pp......",
        "......pp......",
        "......PP......",
        "..............",
    ],
    # ---------------------------------------------------------------- folder
    "folder": [
        "..............",
        "..............",
        ".PPPP.........",
        ".PPPPPPPPPPPP.",
        ".WWpppppppppp.",
        ".pppppppppppp.",
        ".pppppppppppp.",
        ".pppppppppppp.",
        ".pppppppppppp.",
        ".pppppppppppp.",
        ".pppppppppppp.",
        ".PPPPPPPPPPPP.",
        "..............",
        "..............",
    ],
    # ---------------------------------------------------------------- import
    "import": [
        "..............",
        "......pp......",
        "......pp......",
        "......pp......",
        "....pppppp....",
        ".....pppp.....",
        "......pp......",
        "..............",
        ".ll........ll.",
        ".ll........ll.",
        ".ll........ll.",
        ".llllllllllll.",
        "..............",
        "..............",
    ],
    # ---------------------------------------------------------------- export
    "export": [
        "..............",
        "......pp......",
        "....pppppp....",
        ".....pppp.....",
        "......pp......",
        "......pp......",
        "......pp......",
        "..............",
        ".ll........ll.",
        ".ll........ll.",
        ".ll........ll.",
        ".llllllllllll.",
        "..............",
        "..............",
    ],
    # ---------------------------------------------------------------- backup
    "backup": [
        "..............",
        ".pppppppppppp.",
        ".pppppmmppppp.",
        ".PPPPPPPPPPPP.",
        "..llllmmllll..",
        "..llllmmllll..",
        "..llllmmllll..",
        "..llllmmllll..",
        "..llllmmllll..",
        "..llllmmllll..",
        "..llllmmllll..",
        "..LLLLMMLLLL..",
        "..............",
        "..............",
    ],
    # ------------------------------------------------------------------ help
    "help": [
        "..............",
        "....pppppp....",
        "..pp......pp..",
        "..pp......pp..",
        ".........pp...",
        "........pp....",
        ".......pp.....",
        "......pp......",
        "......pp......",
        "......pp......",
        "......pp......",
        "..............",
        "......pp......",
        "......pp......",
    ],
    # ------------------------------------------------------------------ info
    "info": [
        "..............",
        "......bb......",
        "......bb......",
        "..............",
        "....llllll....",
        "......ll......",
        "......ll......",
        "......ll......",
        "......ll......",
        "......ll......",
        "......ll......",
        "......ll......",
        "....llllll....",
        "..............",
    ],
    # ------------------------------------------------------------------ lock
    "lock": [
        "..............",
        "....llllll....",
        "...ll....ll...",
        "...ll....ll...",
        "...ll....ll...",
        "..pWpppppppp..",
        "..pppppppppp..",
        "..ppppVVpppp..",
        "..ppppVVpppp..",
        "..ppppVVpppp..",
        "..pppppppppp..",
        "..PPPPPPPPPP..",
        "..qqqqqqqqqq..",
        "..............",
    ],
    # ------------------------------------------------------------------ save
    "save": [
        "..............",
        ".vvvvvvvvvv...",
        ".vvvvvvvvvvv..",
        ".vvvllllllvvv.",
        ".vvvllVVllvvv.",
        ".vvvllVVllvvv.",
        ".vvvllllllvvv.",
        ".vvvvvvvvvvvv.",
        ".vvwwwwwwwwvv.",
        ".vvwVVVVVVwvv.",
        ".vvwwwwwwwwvv.",
        ".vvwVVVVVVwvv.",
        ".vvvvvvvvvvvv.",
        "..............",
    ],
    # ------------------------------------------------------------- attachment
    # (procedural, defined below)
}


def icon_from_ascii(rows, name=""):
    assert len(rows) == 14, f"{name}: expected 14 rows, got {len(rows)}"
    for i, r in enumerate(rows):
        assert len(r) == 14, f"{name}: row {i} has {len(r)} chars: {r!r}"
    W = H = 16
    out = [["."] * W for _ in range(H)]
    for y in range(14):
        for x in range(14):
            out[y + 1][x + 1] = rows[y][x]

    def is_body(ch):
        return ch not in (".", "-", "o")

    add = []
    for y in range(H):
        for x in range(W):
            if out[y][x] == ".":
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < W and 0 <= ny < H and is_body(out[ny][nx]):
                        add.append((x, y))
                        break
    for x, y in add:
        out[y][x] = "o"
    rgba = new_canvas(W, H)
    for y in range(H):
        for x in range(W):
            ch = out[y][x]
            if ch in (".", "-"):
                continue
            if ch not in ICON_PAL:
                raise KeyError(f"{name}: unknown palette char {ch!r} at {x},{y}")
            rgba[y, x, 0:3] = ICON_PAL[ch]
            rgba[y, x, 3] = 255.0
    return rgba


def _grid_to_rows(g):
    return ["".join(r) for r in g]


def icon_search():
    g = [["."] * 14 for _ in range(14)]
    for y in range(14):
        for x in range(14):
            d = math.hypot(x - 5.5, y - 5.5)
            if d <= 4.75:
                if d <= 3.25:
                    ch = "B"
                    if x + y >= 13:
                        ch = "V"
                    if (x, y) == (4, 4):
                        ch = "W"
                    elif (x, y) in ((5, 4), (4, 5)):
                        ch = "b"
                    g[y][x] = ch
                else:
                    ch = "l"
                    if x + y <= 8:
                        ch = "W"
                    elif x + y >= 13:
                        ch = "L"
                    g[y][x] = ch
    for (x, y) in ((9, 9), (10, 10), (11, 11), (12, 12), (10, 9), (11, 10), (12, 11)):
        g[y][x] = "p"
    g[9][10] = "W"
    return _grid_to_rows(g)


def icon_projects():
    g = [["."] * 14 for _ in range(14)]
    tr = math.radians(-18.0)
    cr, sr = math.cos(tr), math.sin(tr)
    RA, RB = 6.2, 2.1
    ring_back, ring_front = set(), set()
    for y in range(14):
        for x in range(14):
            dx, dy = x - 6.5, y - 6.5
            ru = dx * cr + dy * sr
            rv = -dx * sr + dy * cr
            rho = math.hypot(ru / RA, rv / RB)
            grad = math.hypot(ru / RA ** 2, rv / RB ** 2) / max(rho, 1e-6)
            dpx = (rho - 1.0) / max(grad, 1e-6)
            if abs(dpx) <= 0.9:
                (ring_back if rv < 0 else ring_front).add((x, y))
    planet, planet_ol = set(), set()
    for y in range(14):
        for x in range(14):
            d = math.hypot(x - 6.5, y - 6.5)
            if d <= 3.65:
                planet.add((x, y))
            elif d <= 4.5:
                planet_ol.add((x, y))
    # 1. back ring
    for (x, y) in ring_back:
        g[y][x] = "l" if x < 7 else "L"
    # 2. planet outline + planet
    for (x, y) in planet_ol - ring_front:
        g[y][x] = "o"
    for (x, y) in planet:
        dx, dy = x - 6.5, y - 6.5
        b = -(dx + dy) / (3.65 * 1.55)
        nz = math.sqrt(max(0.0, 1 - (dx * dx + dy * dy) / (3.65 ** 2)))
        b = b * 0.72 + nz * 0.34
        if b > 0.64:
            ch = "p"
        elif b > 0.34:
            ch = "P"
        elif b > -0.02:
            ch = "q"
        else:
            ch = "Q"
        g[y][x] = ch
    g[4][5] = "W"   # glint
    # 3. front ring
    for (x, y) in ring_front:
        g[y][x] = "W" if x <= 5 else ("l" if x <= 10 else "L")
    # 4. dark separation around the front ring where it overlaps the planet
    for (x, y) in list(ring_front):
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            q = (x + dx, y + dy)
            if q in planet or q in planet_ol:
                if q not in ring_front and q not in ring_back:
                    g[q[1]][q[0]] = "o"
    return _grid_to_rows(g)


def icon_settings():
    g = [["."] * 14 for _ in range(14)]
    for y in range(14):
        for x in range(14):
            dx, dy = x - 6.5, y - 6.5
            d = math.hypot(dx, dy)
            ang = math.atan2(dy, dx)
            tooth = math.cos(8.0 * (ang + math.pi / 2.0)) > 0.05
            r_edge = 5.86 if tooth else 4.62
            if d <= r_edge:
                if d <= 1.80:
                    g[y][x] = "-"
                else:
                    t = -(dx + dy) / (2.0 * 5.0)
                    if tooth and d > 4.7 and t > 0.05:
                        ch = "W"
                    elif t > 0.34:
                        ch = "W"
                    elif t > 0.04:
                        ch = "l"
                    elif t > -0.30:
                        ch = "L"
                    else:
                        ch = "v"
                    g[y][x] = ch
    return _grid_to_rows(g)


def icon_clock():
    g = [["."] * 14 for _ in range(14)]
    for y in range(14):
        for x in range(14):
            dx, dy = x - 6.5, y - 6.5
            d = math.hypot(dx, dy)
            if d <= 6.05:
                if d <= 4.55:
                    t = -(dx + dy) / (2.0 * 6.0)
                    g[y][x] = "w" if t > -0.24 else "l"
                else:
                    t = -(dx + dy) / (2.0 * 6.0)
                    if t > 0.28:
                        ch = "W"
                    elif t > -0.04:
                        ch = "l"
                    elif t > -0.32:
                        ch = "L"
                    else:
                        ch = "V"
                    g[y][x] = ch
    # 2px hands: minute up (cols 6-7), hour right (rows 6-7) -> 3 o'clock
    for y in range(3, 6):
        g[y][6] = "V"; g[y][7] = "V"
    for x in range(8, 10):
        g[6][x] = "V"; g[7][x] = "V"
    g[6][6] = "P"; g[6][7] = "V"; g[7][6] = "V"; g[7][7] = "P"
    return _grid_to_rows(g)


def icon_planet():
    g = [["."] * 14 for _ in range(14)]
    for y in range(14):
        for x in range(14):
            dx = (x - 6.5) / 4.7
            dy = (y - 6.5) / 4.7
            d = math.hypot(dx, dy)
            if d <= 1.0:
                nz = math.sqrt(max(0.0, 1 - dx * dx - dy * dy))
                b = dx * -0.50 + dy * -0.62 + nz * 0.60
                land = (math.sin(x * 0.95 + 0.5) + math.sin(y * 0.85 + 1.4)
                        + 0.9 * math.sin((x + y) * 0.52 + 0.2)) > 1.15
                if dy < -0.58 + 0.10 * math.sin(x * 1.2 + 0.6):
                    ch = "W" if b > 0.35 else "b"
                elif land:
                    ch = "g" if b > 0.40 else ("G" if b > 0.05 else "V")
                else:
                    ch = "b" if b > 0.62 else ("B" if b > 0.22 else "V")
                g[y][x] = ch
    if g[4][5] in ("B", "b"):
        g[4][5] = "W"
    return _grid_to_rows(g)


def icon_link():
    g = [["."] * 14 for _ in range(14)]
    ang = math.radians(-45.0)
    ca, sa = math.cos(ang), math.sin(ang)

    def ring(cx_, cy_, a_, b_):
        m = set()
        for y in range(14):
            for x in range(14):
                dx, dy = x - cx_, y - cy_
                ru = dx * ca + dy * sa
                rv = -dx * sa + dy * ca
                rho = math.hypot(ru / a_, rv / b_)
                grad = math.hypot(ru / a_ ** 2, rv / b_ ** 2) / max(rho, 1e-6)
                dpx = (rho - 1.0) / max(grad, 1e-6)
                if abs(dpx) <= 0.95:
                    m.add((x, y))
        return m

    # major axis along the "\" diagonal (ru = (dx+dy)/sqrt2 when ang=-45)
    A = ring(4.6, 4.6, 3.9, 2.15)
    B = ring(9.4, 9.4, 3.9, 2.15)
    for (x, y) in A:
        g[y][x] = "W" if x + y <= 7 else "p"
    for (x, y) in B - A:
        g[y][x] = "l" if x + y <= 17 else "L"
    # interlock: where B overlaps A keep a 1px dark seam
    for (x, y) in (A & B):
        g[y][x] = "p"
    for (x, y) in list(B - A):
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            q = (x + dx, y + dy)
            if q in A and q not in B:
                pass
    return _grid_to_rows(g)


def icon_refresh():
    g = [["."] * 14 for _ in range(14)]
    cx_ = cy_ = 6.5

    def in_tri(px_, py_, tip, base, halfw):
        tx_, ty_ = tip
        bx_, by_ = base
        vx, vy = tx_ - bx_, ty_ - by_
        L2 = vx * vx + vy * vy
        wx, wy = px_ - bx_, py_ - by_
        tpar = (wx * vx + wy * vy) / L2
        if tpar < 0.0 or tpar > 1.12:
            return False
        cross = abs(wx * vy - wy * vx) / math.sqrt(L2)
        half = halfw * (1.0 - max(0.0, min(1.0, tpar))) + 0.4
        return cross <= half

    for y in range(14):
        for x in range(14):
            dx, dy = x - cx_, y - cy_
            d = math.hypot(dx, dy)
            ang = math.degrees(math.atan2(dy, dx)) % 360.0
            if 4.05 <= d <= 5.55 and 200.0 <= ang <= 318.0:
                g[y][x] = "p"
            if 4.05 <= d <= 5.55 and 20.0 <= ang <= 140.0:
                g[y][x] = "l"
    for (end_ang, col, w) in ((318.0, "p", 2.3), (140.0, "l", 2.3)):
        ar = math.radians(end_ang)
        ex = cx_ + 4.8 * math.cos(ar)
        ey = cy_ + 4.8 * math.sin(ar)
        tx_ = -math.sin(ar)
        ty_ = math.cos(ar)
        tip = (ex + 2.7 * tx_, ey + 2.7 * ty_)
        base = (ex - 0.9 * tx_, ey - 0.9 * ty_)
        for y in range(14):
            for x in range(14):
                if in_tri(x, y, tip, base, w):
                    g[y][x] = col
    return _grid_to_rows(g)


def icon_attachment():
    """Diagonal paperclip: sampled from a parametric wire path (original)."""
    g = [["."] * 14 for _ in range(14)]
    pts = []

    def line(x0, y0, x1, y1, n=40):
        for i in range(n + 1):
            t = i / n
            pts.append((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t))

    def arc(cx_, cy_, r_, a0, a1, n=60):
        for i in range(n + 1):
            t = a0 + (a1 - a0) * (i / n)
            pts.append((cx_ + r_ * math.cos(t), cy_ + r_ * math.sin(t)))

    # geometry mirrors the classic paperclip topology, scaled to 14x14
    s = 14.0 / 24.0
    def P(x, y):
        return (x * s, y * s)
    line(*P(21.44, 11.05), *P(12.25, 20.24))
    cx1, cy1 = 8.005, 15.995
    arc(cx1 * s, cy1 * s, 6.0 * s, math.radians(45), math.radians(135))
    line(*P(3.76, 11.75), *P(12.33, 3.18))
    arc(15.165 * s, 6.01 * s, 4.0 * s, math.radians(225), math.radians(315))
    line(*P(18.0, 8.84), *P(9.41, 17.41))
    arc(7.995 * s, 15.995 * s, 2.0 * s, math.radians(45), math.radians(135))
    line(*P(6.58, 14.58), *P(15.07, 6.10))
    seen = set()
    for (fx, fy) in pts:
        x = int(math.floor(fx + 0.5)) - 1
        y = int(math.floor(fy + 0.5)) - 1
        if 0 <= x < 14 and 0 <= y < 14:
            seen.add((x, y))
    for (x, y) in seen:
        g[y][x] = "l"
    # highlight on the upper-left strand
    for (x, y) in list(seen):
        if (x - 1, y - 1) not in seen and (x - 1, y) not in seen and (x, y - 1) not in seen:
            g[y][x] = "W"
    return _grid_to_rows(g)


ICON_PROCEDURAL = {
    "search": icon_search,
    "projects": icon_projects,
    "settings": icon_settings,
    "clock": icon_clock,
    "planet": icon_planet,
    "link": icon_link,
    "refresh": icon_refresh,
    "attachment": icon_attachment,
}

ICON_ORDER = [
    "note", "journal", "plan", "task", "event", "diary", "knowledge", "list",
    "calendar", "search", "missions", "projects", "universes", "settings", "tasks",
    "attachment", "clock", "lock", "save", "edit", "eye", "trash", "link", "plus",
    "close", "minimize", "maximize", "prev", "next", "back", "check", "star",
    "planet", "folder", "import", "export", "backup", "refresh", "volume", "mute",
    "palette", "help", "info",
]


def generate_icons():
    # missions: pennant flag (kept here next to the other icon data)
    rows = ICON_ASCII.get("missions")
    if rows is None:
        ICON_ASCII["missions"] = [
            "..............",
            "..wpPPPPPPp...",
            "..wpPPPPPPPp..",
            "..wpPPPPPPPPp.",
            "..wpPPPPPPPp..",
            "..wpPPPPPPp...",
            "..wpPPPPp.....",
            "..wp..........",
            "..w...........",
            "..w...........",
            "..w...........",
            ".www..........",
            "..............",
            "..............",
        ]
    count = 0
    for name in ICON_ORDER:
        if name in ICON_PROCEDURAL:
            rows = ICON_PROCEDURAL[name]()
        else:
            rows = ICON_ASCII[name]
        arr = icon_from_ascii(rows, name)
        save_rgba(arr, os.path.join(ICONS_DIR, f"{name}.png"))
        count += 1
    print(f"{count} icons written to {ICONS_DIR}")


# ==========================================================================
# MAIN
# ==========================================================================
def main():
    os.makedirs(SPRITES_DIR, exist_ok=True)
    os.makedirs(ICONS_DIR, exist_ok=True)

    sprites = {
        "blackhole.png": gen_blackhole(),
        "planet_terran.png": gen_planet_terran(),
        "planet_ringed.png": gen_planet_ringed(),
        "planet_ice.png": gen_planet_ice(),
        "comet.png": gen_comet(),
        "asteroid_a.png": gen_asteroid_ascii("asteroid_a", ASTEROID_ART["asteroid_a"], ASTEROID_PAL),
        "asteroid_b.png": gen_asteroid_ascii("asteroid_b", ASTEROID_ART["asteroid_b"], ASTEROID_PAL),
        "asteroid_c.png": gen_asteroid_ascii("asteroid_c", ASTEROID_ART["asteroid_c"], ASTEROID_PAL),
        "nebula_a.png": gen_nebula(seed=1337, variant="a"),
        "nebula_b.png": gen_nebula(seed=7331, variant="b"),
        "sparkle.png": gen_sparkle(),
        "logo.png": gen_logo(),
        "cursor.png": gen_cursor(),
    }
    for name, arr in sprites.items():
        save_rgba(arr, os.path.join(SPRITES_DIR, name))

    # application icons (crisp 64x64 -> nearest-neighbour upscale)
    icon64 = gen_app_icon_64()
    for size in (512, 256, 128):
        upscale_nearest(icon64, size).save(os.path.join(ICONS_DIR, f"quazar-{size}.png"), optimize=True)

    if "generate_icons" in globals():
        generate_icons()

    print("Sprites written to", SPRITES_DIR)
    print("Icons written to", ICONS_DIR)


if __name__ == "__main__":
    main()
