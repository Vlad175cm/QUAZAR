#!/usr/bin/env python3
"""QUAZAR - app icon renderer (Gargantua-like black hole).

A small, fully offline, reproducible ray tracer in numpy + PIL:

  * null geodesics around a Schwarzschild black hole (r_s = 1) are integrated
    with a velocity-Verlet scheme using the exact central acceleration
    a = -1.5 * h^2 * r_vec / r^5  (h = |r x v| conserved);
  * the accretion disk (r = 3 .. 6.2 r_s, thin, turbulent) is hit by rays
    crossing the equatorial plane; every crossing contributes emission with
    front-to-back alpha compositing, so the far side of the disk is lensed
    over and under the shadow automatically;
  * Doppler beaming / gravitational redshift brighten the approaching side;
  * a thin photon ring sits on the critical curve b_c = 3*sqrt(3)/2;
  * a procedural star field + faint nebulosity is sampled along escaped rays;
  * bloom, ACES-style filmic tone mapping, vignette and downsample produce the
    final icons.

Outputs (assets/icons/):
  quazar-512.png, quazar-256.png, quazar-128.png, quazar.svg

Usage:
  python3 scripts/render_icon.py                      # full quality
  python3 scripts/render_icon.py --render-size 384 --out /tmp/icon_test
"""
from __future__ import annotations

import argparse
import base64
import math
import os
import struct
import sys
import time

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TWO_PI = 2.0 * np.pi

# ----------------------------------------------------------------------------
# Scene / look parameters (tuned by eye against the reference look:
# Interstellar's Gargantua - warm gold disk, thin photon ring, deep black)
# ----------------------------------------------------------------------------
R_HORIZON = 1.0          # Schwarzschild radius r_s = 1
R_IN = 3.0               # disk inner edge (ISCO = 3 r_s)
R_OUT = 5.75             # disk outer edge
B_CRIT = 1.5 * math.sqrt(3.0)  # 2.598: shadow / photon ring impact parameter

CAM_DIST = 18.0
CAM_ELEV_DEG = 9.5       # camera elevation above the disk plane
TAN_HALF = 0.355         # ~39 deg vertical FOV -> disk spans ~90% of the width

STEP_K = 0.045           # geodesic step dt = STEP_K * r
R_ESC = 48.0
MAX_STEPS = 1400

DISK_GAIN = 1.32         # linear HDR radiance scale of the disk
BETA_SCALE = 0.70        # fraction of physical orbital speed for Doppler beaming
BEAM_EXP = 2.4           # beaming exponent
RING_GAIN = 2.9          # photon ring radiance
RING_SIGMA = 0.028       # photon ring thickness in r_s (impact parameter)

EXPOSURE = 0.78
BLOOM_W = (0.22, 0.14, 0.09, 0.055)   # weights for 4 gaussian bloom octaves
BLOOM_SIG = (0.0022, 0.0065, 0.018, 0.050)  # as fraction of render size
STREAK_W = 0.07          # horizontal anamorphic streak weight

ICON_BG_FALLBACK = (3, 4, 8)


# ----------------------------------------------------------------------------
# Small helpers
# ----------------------------------------------------------------------------
def smoothstep(a: float, b: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - a) / (b - a), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def normalize(v: np.ndarray) -> np.ndarray:
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def srgb_encode(x: np.ndarray) -> np.ndarray:
    x = np.clip(x, 0.0, 1.0)
    return np.where(x <= 0.0031308, 12.92 * x, 1.055 * np.power(x, 1.0 / 2.4) - 0.055)


def aces_tonemap(x: np.ndarray) -> np.ndarray:
    """Narkowicz ACES filmic approximation (linear in, linear out)."""
    x = np.maximum(x, 0.0)
    return np.clip((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0)


# ----------------------------------------------------------------------------
# Procedural sky: star field on an equirectangular map (4096 x 2048)
# ----------------------------------------------------------------------------
def build_skymap(rng: np.random.Generator, W: int = 4096, H: int = 2048, n_stars: int = 1400) -> np.ndarray:
    sky = np.zeros((H, W, 3), dtype=np.float32)

    # --- very faint large-scale nebulosity (deep blue + ember tones) --------
    u = (np.arange(W, dtype=np.float32) + 0.5) / W
    v = (np.arange(H, dtype=np.float32) + 0.5) / H
    uu, vv = np.meshgrid(u, v)
    neb_blue = np.zeros((H, W), dtype=np.float32)
    neb_warm = np.zeros((H, W), dtype=np.float32)
    for k in range(1, 7):
        ku = rng.integers(1, 4) * (1 if rng.random() < 0.5 else -1)
        kv = rng.uniform(0.6, 2.2) * (1 if rng.random() < 0.5 else -1)
        ph = rng.uniform(0, TWO_PI)
        w = rng.uniform(0.5, 1.0) / k
        neb_blue += w * np.sin(TWO_PI * (ku * uu + kv * vv) + ph).astype(np.float32)
        ph = rng.uniform(0, TWO_PI)
        ku2 = rng.integers(1, 5) * (1 if rng.random() < 0.5 else -1)
        kv2 = rng.uniform(0.5, 2.0) * (1 if rng.random() < 0.5 else -1)
        neb_warm += w * np.sin(TWO_PI * (ku2 * uu + kv2 * vv) + ph).astype(np.float32)
    neb_blue = np.clip(neb_blue / 3.2, -1, 1)
    neb_warm = np.clip(neb_warm / 3.2, -1, 1)
    base = np.empty((H, W, 3), dtype=np.float32)
    base[..., 0] = 0.0018 + 0.0030 * np.clip(neb_warm, 0, 1) + 0.0016 * np.clip(neb_blue, 0, 1)
    base[..., 1] = 0.0022 + 0.0020 * np.clip(neb_warm, 0, 1) + 0.0024 * np.clip(neb_blue, 0, 1)
    base[..., 2] = 0.0042 + 0.0012 * np.clip(neb_warm, 0, 1) + 0.0050 * np.clip(neb_blue, 0, 1)
    sky += base

    # --- stars ---------------------------------------------------------------
    # palette: (r, g, b) linear tints from cool blue-white to warm orange
    palette = np.array([
        [0.72, 0.82, 1.00],   # blue-white
        [0.86, 0.91, 1.00],   # cool white
        [1.00, 0.98, 0.94],   # white
        [1.00, 0.90, 0.74],   # warm white
        [1.00, 0.76, 0.50],   # amber
        [1.00, 0.58, 0.34],   # orange
    ], dtype=np.float32)
    pal_w = np.array([0.16, 0.22, 0.26, 0.20, 0.11, 0.05])
    for _ in range(n_stars):
        u0 = rng.uniform(0.0, 1.0)
        v0 = math.asin(rng.uniform(-1.0, 1.0)) / math.pi + 0.5
        # brightness: many faint stars, a few bright beacons
        r = rng.uniform(0.0, 1.0)
        b = 0.05 + 1.25 * (r ** 6.0) * rng.uniform(0.5, 1.0)
        if rng.random() < 0.035:
            b = rng.uniform(0.9, 2.2)      # rare bright star
        col = palette[rng.choice(len(palette), p=pal_w)]
        sig = 0.85 + 0.55 * math.sqrt(b)   # gaussian sigma in map pixels
        rad = int(math.ceil(3.2 * sig)) + 1
        cx = u0 * W - 0.5
        cy = v0 * H - 0.5
        ix = int(math.floor(cx))
        iy = int(math.floor(cy))
        xs = np.arange(ix - rad, ix + rad + 1)
        ys = np.arange(iy - rad, iy + rad + 1)
        gy = np.exp(-0.5 * ((ys - cy) / sig) ** 2).astype(np.float32)
        gx = np.exp(-0.5 * ((xs - cx) / sig) ** 2).astype(np.float32)
        patch = np.outer(gy, gx) * (b / (TWO_PI * sig * sig) * 5.2)
        y0, y1 = max(0, ys[0]), min(H - 1, ys[-1])
        if y1 < y0:
            continue
        py = slice(y0 - ys[0], y1 - ys[0] + 1)
        cols = np.mod(xs, W)
        for c in range(3):
            sky[y0:y1 + 1, cols, c] += (patch[py, :] * col[c])
    return sky


def sample_skymap(sky: np.ndarray, dirs: np.ndarray) -> np.ndarray:
    """Bilinear sample equirect map for world directions dirs (k, 3)."""
    H, W, _ = sky.shape
    dx, dy, dz = dirs[:, 0], dirs[:, 1], dirs[:, 2]
    u = np.mod(np.arctan2(dx, dz) / TWO_PI, 1.0)
    v = np.arcsin(np.clip(dy, -1.0, 1.0)) / math.pi + 0.5
    fx = u * W - 0.5
    fy = np.clip(v * H - 0.5, 0.0, H - 1.001)
    x0 = np.floor(fx).astype(np.int64)
    tx = (fx - x0).astype(np.float32)[:, None]
    x0 %= W
    x1 = (x0 + 1) % W
    y0 = np.floor(fy).astype(np.int64)
    ty = (fy - y0).astype(np.float32)[:, None]
    y1 = np.minimum(y0 + 1, H - 1)
    c00 = sky[y0, x0]
    c10 = sky[y0, x1]
    c01 = sky[y1, x0]
    c11 = sky[y1, x1]
    top = c00 * (1.0 - tx) + c10 * tx
    bot = c01 * (1.0 - tx) + c11 * tx
    return (top * (1.0 - ty) + bot * ty).astype(np.float64)


# ----------------------------------------------------------------------------
# Camera
# ----------------------------------------------------------------------------
def make_camera(S: int):
    elev = math.radians(CAM_ELEV_DEG)
    C = np.array([0.0, CAM_DIST * math.sin(elev), CAM_DIST * math.cos(elev)], dtype=np.float64)
    F = normalize(-C)
    R = normalize(np.cross(F, np.array([0.0, 1.0, 0.0])))
    U = np.cross(R, F)
    lin = (np.arange(S, dtype=np.float64) + 0.5) / S * 2.0 - 1.0
    gx, gy = np.meshgrid(lin, -lin)  # row 0 is the top row (py = +1)
    dirs = (F[None, None, :] + (gx * TAN_HALF)[..., None] * R + (gy * TAN_HALF)[..., None] * U)
    dirs = normalize(dirs.reshape(-1, 3))
    pos0 = np.broadcast_to(C, dirs.shape).copy()
    return C, pos0, dirs


# ----------------------------------------------------------------------------
# Accretion disk shading
# ----------------------------------------------------------------------------
# colour ramp by radius (t=0 inner white-gold -> t=1 outer ember)
RAMP_T = np.array([0.00, 0.16, 0.40, 0.68, 0.88, 1.00])
RAMP_R = np.array([1.00, 1.00, 1.00, 0.94, 0.74, 0.52])
RAMP_G = np.array([0.91, 0.76, 0.48, 0.27, 0.125, 0.075])
RAMP_B = np.array([0.74, 0.42, 0.14, 0.040, 0.012, 0.008])


def disk_shade(p: np.ndarray, rad: np.ndarray, n_obs: np.ndarray, gain: float = 1.0):
    """Return (rgb radiance (k,3), alpha (k,)) for disk plane crossings."""
    k = len(rad)
    lnr = np.log(rad)
    phi = np.arctan2(p[:, 2], p[:, 0])

    # --- radial flux profile: hot inner edge + extended outer falloff --------
    inner_boost = 1.0 + 1.5 * np.exp(-0.5 * ((rad - 3.32) / 0.40) ** 2)
    flux = (R_IN / rad) ** 2.05 * inner_boost

    # --- turbulent streaks: logarithmic spiral filaments ---------------------
    f1 = np.sin(7.0 * phi + 9.0 * lnr + 0.4)
    f2 = np.sin(13.0 * phi - 14.0 * lnr + 2.1)
    f3 = np.sin(21.0 * phi + 26.0 * lnr + 4.0)
    f4 = np.sin(34.0 * phi - 41.0 * lnr + 1.2)
    f5 = np.sin(55.0 * phi + 30.0 * lnr + 5.3)
    f6 = np.sin(89.0 * phi - 64.0 * lnr + 3.3)
    mod = 0.5 + 0.5 * (0.30 * f1 + 0.24 * f2 + 0.19 * f3 + 0.13 * f4 + 0.09 * f5 + 0.05 * f6)
    dens = 0.34 + 0.66 * mod
    flux = flux * (dens ** 1.85)

    # --- edges / opacity ------------------------------------------------------
    edge_in = smoothstep(0.0, 0.22, rad - R_IN)
    edge_out_alpha = 1.0 - smoothstep(R_OUT - 0.9, R_OUT, rad)
    alpha = np.clip(edge_in * edge_out_alpha * (0.72 + 0.28 * dens), 0.0, 1.0)
    edge_out_flux = 1.0 - smoothstep(R_OUT - 2.6, R_OUT, rad)

    # --- Doppler beaming + gravitational redshift -----------------------------
    # circular orbit, angular momentum along -Y: x>0 side moves toward camera (+Z)
    v_dir = np.empty_like(p)
    v_dir[:, 0] = -p[:, 2]
    v_dir[:, 1] = 0.0
    v_dir[:, 2] = p[:, 0]
    v_dir /= rad[:, None]
    beta = BETA_SCALE * np.sqrt(0.5 / rad)
    gamma = 1.0 / np.sqrt(1.0 - beta * beta)
    cos_t = np.sum(v_dir * n_obs, axis=1)
    dop = 1.0 / (gamma * (1.0 - beta * cos_t))
    grav = np.sqrt(np.clip(1.0 - 1.0 / rad, 0.0, 1.0))
    g = dop * grav
    beam = g ** BEAM_EXP

    # --- colour: radial ramp, shifted slightly hotter/cooler by Doppler ------
    tcol = np.clip((rad - R_IN) / (R_OUT - R_IN), 0.0, 1.0)
    tcol = np.clip(tcol - 0.10 * (g - grav), 0.0, 1.0)
    r = np.interp(tcol, RAMP_T, RAMP_R)
    gg = np.interp(tcol, RAMP_T, RAMP_G)
    b = np.interp(tcol, RAMP_T, RAMP_B)
    rgb = np.stack([r, gg, b], axis=1)

    radiance = flux * edge_out_flux * beam * gain
    rgb = rgb * radiance[:, None]
    return rgb, alpha


# ----------------------------------------------------------------------------
# Geodesic ray tracer
# ----------------------------------------------------------------------------
def trace(pos0: np.ndarray, dir0: np.ndarray, sky: np.ndarray, verbose: bool = True):
    n = len(dir0)
    h = np.cross(pos0, dir0)
    h2_all = np.sum(h * h, axis=1)

    col = np.zeros((n, 3), dtype=np.float64)
    trans = np.ones(n, dtype=np.float64)
    captured = np.zeros(n, dtype=bool)
    sky_contrib = np.zeros((n, 3), dtype=np.float64)
    crossed_any = np.zeros(n, dtype=np.int32)

    idx = np.arange(n)
    pos = pos0.copy()
    vel = dir0.copy()
    h2 = h2_all.copy()
    tr = np.ones(n, dtype=np.float64)

    t0 = time.time()
    total_steps = 0
    for step in range(MAX_STEPS):
        m = len(idx)
        if m == 0:
            break
        total_steps += m
        r2 = np.sum(pos * pos, axis=1)
        r = np.sqrt(r2)

        # horizon absorption
        hit = r < R_HORIZON
        if np.any(hit):
            captured[idx[hit]] = True
            keep = ~hit
            idx = idx[keep]; pos = pos[keep]; vel = vel[keep]; h2 = h2[keep]; tr = tr[keep]
            if len(idx) == 0:
                break

        # velocity-Verlet step with dt ~ r
        dt = STEP_K * r[~hit] if np.any(hit) else STEP_K * r
        r = r[~hit] if np.any(hit) else r
        inv_r5 = 1.0 / (r * r * r * r * r)
        a0 = (-1.5 * h2 * inv_r5)[:, None] * pos
        pos_new = pos + vel * dt[:, None] + (0.5 * dt * dt)[:, None] * a0
        rn2 = np.sum(pos_new * pos_new, axis=1)
        rn = np.sqrt(rn2)
        a1 = (-1.5 * h2 / (rn2 * rn2 * rn))[:, None] * pos_new
        vel_new = vel + (0.5 * dt)[:, None] * (a0 + a1)

        # equatorial plane crossing (y sign change)
        y0 = pos[:, 1]
        y1 = pos_new[:, 1]
        cross = (y0 * y1) < 0.0
        if np.any(cross):
            ci = np.nonzero(cross)[0]
            frac = y0[ci] / (y0[ci] - y1[ci])
            pc = pos[ci] + frac[:, None] * (pos_new[ci] - pos[ci])
            rad = np.sqrt(pc[:, 0] ** 2 + pc[:, 2] ** 2)
            in_disk = (rad >= R_IN) & (rad <= R_OUT)
            if np.any(in_disk):
                di = ci[in_disk]
                pcd = pc[in_disk]
                radd = rad[in_disk]
                vmc = vel[di] + (a0[di] * (frac[in_disk] * dt[di])[:, None])
                n_obs = -vmc / np.maximum(np.linalg.norm(vmc, axis=1, keepdims=True), 1e-12)
                rgb, alpha = disk_shade(pcd, radd, n_obs, gain=DISK_GAIN)
                gi = idx[di]
                a = alpha
                col[gi] += (tr[di] * a)[:, None] * rgb
                tr[di] *= (1.0 - a)
                crossed_any[gi] += 1

        # escape check (moving outward beyond R_ESC)
        escaped = (rn > R_ESC) & (np.sum(pos_new * vel_new, axis=1) > 0.0)
        if np.any(escaped):
            ei = np.nonzero(escaped)[0]
            sky_contrib[idx[ei]] = (tr[ei])[:, None] * sample_skymap(sky, normalize(vel_new[ei]))
            keep = ~escaped
            idx = idx[keep]; pos = pos_new[keep]; vel = vel_new[keep]
            h2 = h2[keep]; tr = tr[keep]
        else:
            pos = pos_new; vel = vel_new

        # drop fully opaque rays
        if len(idx):
            opaque = tr < 0.004
            if np.any(opaque):
                keep = ~opaque
                idx = idx[keep]; pos = pos[keep]; vel = vel[keep]
                h2 = h2[keep]; tr = tr[keep]

    # any rays still active after MAX_STEPS are deep in the photon sphere: capture
    if len(idx):
        captured[idx] = True
    if verbose:
        print(f"  traced {n} rays, {total_steps/1e6:.1f}M ray-steps in {time.time()-t0:.1f}s, "
              f"captured {int(captured.sum())} ({captured.mean()*100:.1f}%)")

    col += sky_contrib
    trans[captured] = 0.0
    return col, trans, captured


# ----------------------------------------------------------------------------
# Bloom / post-processing
# ----------------------------------------------------------------------------
def _gauss_blur_fft(img: np.ndarray, sigma_x: float, sigma_y: float) -> np.ndarray:
    """Gaussian blur of (H, W, C) float image with zero padding (no wrap)."""
    H, W, C = img.shape
    ph = int(min(H, 4 * sigma_y + 8))
    pw = int(min(W, 4 * sigma_x + 8))
    # pad to friendly sizes
    Hp = 1 << int(math.ceil(math.log2(H + 2 * ph)))
    Wp = 1 << int(math.ceil(math.log2(W + 2 * pw)))
    out = np.empty_like(img)
    fy = np.fft.fftfreq(Hp)[:, None]
    fx = np.fft.rfftfreq(Wp)[None, :]
    G = np.exp(-2.0 * (math.pi ** 2) * ((fx * sigma_x) ** 2 + (fy * sigma_y) ** 2))
    for c in range(C):
        buf = np.zeros((Hp, Wp), dtype=np.float64)
        buf[ph:ph + H, pw:pw + W] = img[..., c]
        F = np.fft.rfft2(buf)
        F *= G
        blurred = np.fft.irfft2(F, s=(Hp, Wp))
        out[..., c] = blurred[ph:ph + H, pw:pw + W]
    return out


def postprocess(img: np.ndarray, S: int) -> np.ndarray:
    """img: (S, S, 3) linear HDR. Returns (S, S, 3) sRGB [0,1]."""
    lum = img.max(axis=2, keepdims=True)
    # keep bloom source bounded so tiny stars do not blow out the glow
    src = np.minimum(img, 12.0)
    bloom = np.zeros_like(img)
    for w, sf in zip(BLOOM_W, BLOOM_SIG):
        sg = sf * S
        bloom += w * _gauss_blur_fft(src, sg, sg)
    streak = _gauss_blur_fft(src, 0.045 * S, 0.0016 * S)
    out = img + bloom + STREAK_W * streak

    # gentle exposure and filmic tone map
    x = out * EXPOSURE
    x = aces_tonemap(x)

    # vignette (keeps the corners deep, dark and calm)
    lin = (np.arange(S, dtype=np.float64) + 0.5) / S * 2.0 - 1.0
    gx, gy = np.meshgrid(lin, lin)
    rr = np.sqrt(gx * gx + gy * gy) / math.sqrt(2.0)
    vig = 1.0 - 0.26 * smoothstep(0.42, 1.0, rr)
    x = x * vig[..., None]

    return srgb_encode(x)


# ----------------------------------------------------------------------------
# Output
# ----------------------------------------------------------------------------
def float_resize(img: np.ndarray, size: int) -> np.ndarray:
    """Lanczos resize of a (H, W, 3) float image via PIL 'F' images."""
    H, W, C = img.shape
    out = np.empty((size, size, C), dtype=np.float64)
    for c in range(C):
        ch = Image.fromarray(img[..., c].astype(np.float32), mode="F")
        out[..., c] = np.asarray(ch.resize((size, size), Image.LANCZOS), dtype=np.float64)
    return out


def quantize_srgb(img: np.ndarray, seed: int = 7, dither: float = 0.6) -> np.ndarray:
    """Add sub-LSB dither and quantise to uint8 (prevents banding in dark gradients)."""
    rng = np.random.default_rng(seed)
    x = img * 255.0 + rng.uniform(-dither, dither, img.shape)
    return np.clip(np.round(x), 0, 255).astype(np.uint8)


def write_svg(path: str, png_path: str, size: int = 512) -> None:
    """Self-contained SVG wrapper embedding the 512 px raster (pixel-identical)."""
    with open(png_path, "rb") as f:
        b64 = base64.b64encode(f.read()).decode("ascii")
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
        f'width="{size}" height="{size}" viewBox="0 0 {size} {size}">\n'
        f'  <title>QUAZAR</title>\n'
        f'  <desc>Gargantua-like black hole emblem: deep shadow, glowing gold accretion disk, '
        f'photon ring. Raster artwork embedded for identical rendering everywhere.</desc>\n'
        f'  <image x="0" y="0" width="{size}" height="{size}" '
        f'preserveAspectRatio="xMidYMid meet" '
        f'href="data:image/png;base64,{b64}" xlink:href="data:image/png;base64,{b64}"/>\n'
        f'</svg>\n'
    )
    with open(path, "w", encoding="ascii") as f:
        f.write(svg)


def render(render_size: int, out_dir: str | None, preview_master: str | None, sizes, seed: int = 20261226):
    t0 = time.time()
    rng = np.random.default_rng(seed)
    print(f"[1/4] sky map ...")
    sky = build_skymap(rng)
    print(f"[2/4] camera + rays ({render_size}x{render_size}) ...")
    C, pos0, dir0 = make_camera(render_size)
    print(f"[3/4] geodesic ray trace ...")
    col, trans, captured = trace(pos0, dir0, sky)

    # photon ring on the critical curve: visible only where the ray is not
    # captured and not blocked by the foreground disk (uses the final transmittance)
    b = np.linalg.norm(np.cross(pos0, dir0), axis=1)
    ring = np.exp(-0.5 * ((b - B_CRIT) / RING_SIGMA) ** 2)
    # slight warm-white colour shift across the ring (golden)
    ring_rgb = np.stack([ring * 1.00, ring * 0.83, ring * 0.58], axis=1) * RING_GAIN
    col = col + (trans * (captured == 0))[:, None] * ring_rgb

    img = col.reshape(render_size, render_size, 3)
    print(f"[4/4] post-process ...")
    srgb = postprocess(img, render_size)

    if preview_master:
        master = quantize_srgb(srgb, seed=seed)
        Image.fromarray(master, "RGB").save(preview_master)

    if out_dir:
        os.makedirs(out_dir, exist_ok=True)
        p512 = None
        for s in sizes:
            if s == render_size:
                rs = srgb
            else:
                rs = float_resize(srgb, s)
            # re-quantise without double dithering issues: resize already smooth
            arr = quantize_srgb(np.clip(rs, 0.0, 1.0), seed=seed + s, dither=0.5)
            p = os.path.join(out_dir, f"quazar-{s}.png")
            Image.fromarray(arr, "RGB").save(p, optimize=True)
            print(f"  wrote {p} ({os.path.getsize(p)} bytes)")
            if s == 512:
                p512 = p
        if p512:
            svg_path = os.path.join(out_dir, "quazar.svg")
            write_svg(svg_path, p512)
            print(f"  wrote {svg_path} ({os.path.getsize(svg_path)} bytes)")
    print(f"done in {time.time()-t0:.1f}s")


def main() -> int:
    ap = argparse.ArgumentParser(description="Render QUAZAR app icon")
    ap.add_argument("--render-size", type=int, default=1024, help="internal ray-trace resolution (default 1024)")
    ap.add_argument("--out", type=str, default=os.path.join(ROOT, "assets", "icons"), help="output directory for icons")
    ap.add_argument("--sizes", type=str, default="512,256,128", help="comma separated PNG sizes")
    ap.add_argument("--preview-master", type=str, default=None, help="optional path for a full-res PNG of the render")
    ap.add_argument("--no-write", action="store_true", help="trace/postprocess only (use with --preview-master)")
    ap.add_argument("--seed", type=int, default=20261226)
    args = ap.parse_args()
    sizes = [int(x) for x in args.sizes.split(",") if x.strip()]
    render(args.render_size, None if args.no_write else args.out, args.preview_master, sizes, args.seed)
    return 0


if __name__ == "__main__":
    sys.exit(main())
