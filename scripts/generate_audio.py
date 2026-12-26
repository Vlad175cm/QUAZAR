#!/usr/bin/env python3
"""QUAZAR - offline audio asset generator.

Generates every audio asset of the app from scratch with numpy + the Python
standard library (`wave`). No external samples, no recordings, no copyrighted
material - every sound is synthesised here.

Outputs (assets/audio/):
  ambient_gargantua.wav    60 s seamless stereo 44.1 kHz 16-bit loop
  ambient_event_horizon.wav 60 s seamless stereo 44.1 kHz 16-bit loop
  click.wav, select.wav, open.wav, create.wav, supernova.wav,
  portal.wav, unlock.wav, deny.wav, whoosh.wav, pulse.wav
                           mono 44.1 kHz 16-bit SFX (peak <= 0.85, faded out)

Seamless loops: every oscillator frequency and LFO is quantised to a whole
number of cycles per loop (k / T), filtered noise is synthesised directly in
the frequency domain at loop length N, and reverb is a circular convolution.
The result is mathematically periodic; sample N-1 flows into sample 0.

Usage:
  python3 scripts/generate_audio.py            # regenerate everything
  python3 scripts/generate_audio.py --check    # only print stats of files

Reproducible: all randomness comes from seeded numpy Generators.
"""
from __future__ import annotations

import argparse
import math
import os
import sys
import time
import wave

import numpy as np

SR = 44100
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(ROOT, "assets", "audio")

TWO_PI = 2.0 * np.pi


# --------------------------------------------------------------------------
# Small utilities
# --------------------------------------------------------------------------
def fq(f: float, T: float) -> float:
    """Quantise a frequency to an integer number of cycles per loop length T."""
    return round(f * T) / T


def db_to_lin(db: float) -> float:
    return 10.0 ** (db / 20.0)


def rms(x: np.ndarray) -> float:
    return float(np.sqrt(np.mean(np.square(x.astype(np.float64)))))


def rms_db(x: np.ndarray) -> float:
    r = rms(x)
    return 20.0 * math.log10(r) if r > 0 else -120.0


def peak(x: np.ndarray) -> float:
    return float(np.max(np.abs(x)))


def pan_gains(pan: float) -> tuple[float, float]:
    """Constant-power pan, pan in [-1, 1]."""
    a = (max(-1.0, min(1.0, pan)) + 1.0) * math.pi / 4.0
    return math.cos(a), math.sin(a)


def add_pan(L: np.ndarray, R: np.ndarray, sig: np.ndarray, pan: float, gain: float = 1.0) -> None:
    gl, gr = pan_gains(pan)
    L += sig * (gl * gain)
    R += sig * (gr * gain)


def fade_edges(x: np.ndarray, fade_in: float, fade_out: float, sr: int = SR) -> np.ndarray:
    """In-place raised-cosine fade in/out (seconds). Returns x."""
    n = len(x)
    ni = min(n, int(round(fade_in * sr)))
    no = min(n, int(round(fade_out * sr)))
    if ni > 0:
        r = 0.5 - 0.5 * np.cos(np.pi * (np.arange(ni) + 0.5) / ni)
        x[:ni] *= r
    if no > 0:
        r = 0.5 + 0.5 * np.cos(np.pi * (np.arange(no) + 0.5) / no)
        x[n - no:] *= r
    return x


# --------------------------------------------------------------------------
# WAV I/O
# --------------------------------------------------------------------------
def write_wav(path: str, data: np.ndarray, sr: int = SR) -> None:
    """Write float array in [-1, 1] as 16-bit PCM WAV.

    data shape: (N,) mono or (2, N) stereo.
    """
    if data.ndim == 1:
        ch = 1
        inter = data
    else:
        ch = data.shape[0]
        inter = data.T.reshape(-1)
    pcm = np.round(np.clip(inter, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(ch)
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes(pcm.tobytes())


def read_wav(path: str) -> tuple[np.ndarray, int, int]:
    with wave.open(path, "rb") as w:
        ch = w.getnchannels()
        sr = w.getframerate()
        n = w.getnframes()
        raw = w.readframes(n)
    x = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    if ch > 1:
        x = x.reshape(-1, ch).T
    return x, sr, ch


# --------------------------------------------------------------------------
# Spectral noise helpers (inherently periodic when built at length N)
# --------------------------------------------------------------------------
def periodic_noise(n: int, rng: np.random.Generator, shape_fn, sr: int = SR) -> np.ndarray:
    """Gaussian noise, exactly periodic over n samples, with magnitude shape_fn(f)."""
    freqs = np.fft.rfftfreq(n, 1.0 / sr)
    mag = shape_fn(freqs).astype(np.float64)
    mag[0] = 0.0
    ph = rng.uniform(0.0, TWO_PI, len(freqs))
    X = mag * np.exp(1j * ph)
    x = np.fft.irfft(X, n)
    s = np.std(x)
    return x / s if s > 0 else x


def lognorm_shape(fc: float, width_oct: float, floor: float = 0.0):
    """Gaussian band on a log-frequency axis (width in octaves)."""
    def shape(f: np.ndarray) -> np.ndarray:
        f = np.maximum(f, 1e-3)
        return np.exp(-0.5 * (np.log2(f / fc) / width_oct) ** 2) + floor
    return shape


def hp_shape(fc: float, order: int = 2):
    def shape(f: np.ndarray) -> np.ndarray:
        r = np.maximum(f, 1e-3) / fc
        return r ** order / np.sqrt(1.0 + r ** (2 * order))
    return shape


def lp_shape(fc: float, order: int = 2):
    def shape(f: np.ndarray) -> np.ndarray:
        r = np.maximum(f, 1e-3) / fc
        return 1.0 / np.sqrt(1.0 + r ** (2 * order))
    return shape


def circular_reverb(x: np.ndarray, ir: np.ndarray) -> np.ndarray:
    """Circular convolution (keeps loop periodicity exactly)."""
    n = len(x)
    return np.fft.irfft(np.fft.rfft(x) * np.fft.rfft(ir, n), n)


def make_ir(n: int, rng: np.random.Generator, rt60: float, predelay: float = 0.02,
            lp_hz: float = 5200.0, hp_hz: float = 140.0, sr: int = SR) -> np.ndarray:
    """Decaying noise impulse response with a gentle low/high roll-off.

    Built at loop length n so circular convolution wraps seamlessly.
    """
    t = np.arange(n) / sr
    tau = rt60 / 6.9078
    pd = int(predelay * sr)
    env = np.zeros(n)
    env[pd:] = 10.0 ** (-3.0 * (t[: n - pd]) / rt60)
    # smooth build-up of the diffuse tail (first 60 ms)
    build = np.clip(t / 0.06, 0.0, 1.0)
    env *= build
    noise = rng.standard_normal(n)
    ir = noise * env
    shape = lambda f: lp_shape(lp_hz, 2)(f) * hp_shape(hp_hz, 2)(f)
    freqs = np.fft.rfftfreq(n, 1.0 / sr)
    ir = np.fft.irfft(np.fft.rfft(ir) * shape(freqs), n)
    e = math.sqrt(float(np.sum(ir * ir)))
    return ir / e if e > 0 else ir


def analytic_sweep(n: int, rng: np.random.Generator, fc: np.ndarray, bw_hz: float, sr: int = SR) -> np.ndarray:
    """Narrow-band noise whose centre frequency follows fc(t).

    `bw_hz` is the (approximate) full width of the baseband noise. The result
    has unit RMS.
    """
    w = rng.standard_normal(n)
    W = np.fft.fft(w)
    freqs = np.fft.fftfreq(n, 1.0 / sr)
    # analytic signal: keep positive frequencies only
    Z = np.zeros(n, dtype=np.complex128)
    pos = freqs > 0
    Z[pos] = 2.0 * W[pos]
    Z[~pos] = 0.0
    # baseband shaping: Gaussian around 0 Hz with sigma = bw/2.35 (two-sided)
    bw = float(np.mean(bw_hz)) if np.ndim(bw_hz) > 0 else float(bw_hz)
    sigma = max(bw, 1.0) / 2.35
    Z *= np.exp(-0.5 * (freqs / sigma) ** 2)
    z = np.fft.ifft(Z)
    phase = TWO_PI * np.cumsum(fc) / sr
    y = np.real(z * np.exp(1j * phase))
    s = np.std(y)
    return y / s if s > 0 else y


def band_noise(n: int, rng: np.random.Generator, lo: float, hi: float, slope: float = 0.0,
               sr: int = SR) -> np.ndarray:
    """Static band-limited noise (unit RMS), smooth edges, optional spectral slope (dB/oct-ish)."""
    def shape(f: np.ndarray) -> np.ndarray:
        f = np.maximum(f, 1e-3)
        a = 1.0 / (1.0 + (lo / f) ** 4)
        b = 1.0 / (1.0 + (f / hi) ** 4)
        s = a * b
        if slope != 0.0:
            s = s * (np.maximum(f, 20.0) / 1000.0) ** (slope / 6.0206)
        return s
    return periodic_noise(n, rng, shape, sr)


# --------------------------------------------------------------------------
# Instruments
# --------------------------------------------------------------------------
def bell(f: float, dur: float, rng: np.random.Generator, decay: float = 1.0, attack: float = 0.006,
         partials=((1.0, 1.0, 1.0), (2.0, 0.32, 0.72), (2.76, 0.20, 0.42), (4.07, 0.09, 0.28), (5.40, 0.05, 0.18)),
         sr: int = SR) -> np.ndarray:
    """Soft inharmonic bell / glass tone with exponential partial decays."""
    n = int(dur * sr)
    t = np.arange(n) / sr
    y = np.zeros(n)
    for ratio, amp, dscale in partials:
        if f * ratio > min(15000.0, 0.45 * sr):
            continue
        y += amp * np.sin(TWO_PI * f * ratio * t + rng.uniform(0, TWO_PI)) * np.exp(-t / (decay * dscale))
    y *= 1.0 - np.exp(-t / max(attack, 1e-4))
    fade_edges(y, 0.0, min(0.08, dur * 0.3), sr)
    return y


def glass_tone(f: float, dur: float, rng: np.random.Generator, attack: float = 0.5, release: float = 0.8,
               sr: int = SR) -> np.ndarray:
    """Slow, weightless sine + soft octave/fifth with long swell in/out."""
    n = int(dur * sr)
    t = np.arange(n) / sr
    env = np.clip(t / attack, 0.0, 1.0) ** 2
    env *= np.clip((dur - t) / release, 0.0, 1.0) ** 2
    env = 0.5 - 0.5 * np.cos(np.pi * env)
    y = np.sin(TWO_PI * f * t + rng.uniform(0, TWO_PI))
    y += 0.22 * np.sin(TWO_PI * 2.0 * f * t + rng.uniform(0, TWO_PI))
    y += 0.10 * np.sin(TWO_PI * 3.0 * f * t + rng.uniform(0, TWO_PI))
    return y * env


def section_envelope(n: int, k: int, n_sections: int, overlap: float = 0.30) -> np.ndarray:
    """Periodic partition-of-unity envelope for chord k of n_sections (crossfaded)."""
    s = (np.arange(n, dtype=np.float64) / n) * n_sections
    d = np.mod(s - k, n_sections)
    o = overlap
    w = np.zeros(n)
    rise = d < o / 2.0
    fall = (d >= 1.0 - o / 2.0) & (d < 1.0 + o / 2.0)
    full = (d >= o / 2.0) & (d < 1.0 - o / 2.0)
    w[full] = 1.0
    w[rise] = 0.5 - 0.5 * np.cos(np.pi * (d[rise] + o / 2.0) / o)
    w[fall] = 0.5 + 0.5 * np.cos(np.pi * (d[fall] - (1.0 - o / 2.0)) / o)
    return w


WT_SIZE = 32768


def build_wavetable(amps, phases, M: int = WT_SIZE) -> np.ndarray:
    """One cycle of sum_h amps[h-1] * sin(h*theta + phases[h-1]) sampled on M points."""
    k = np.arange(M, dtype=np.float64)
    tab = np.zeros(M)
    for h, (a, ph) in enumerate(zip(amps, phases), start=1):
        tab += a * np.sin(TWO_PI * h * k / M + ph)
    return tab


def wt_lookup(theta_cycles: np.ndarray, tab: np.ndarray, M: int = WT_SIZE) -> np.ndarray:
    """Evaluate a wavetable at theta (in cycles, arbitrary real) with linear interpolation."""
    u = np.mod(theta_cycles, 1.0) * M
    i0 = u.astype(np.int32)
    i0[i0 >= M] = 0
    fr = u - i0
    i1 = i0 + 1
    i1[i1 >= M] = 0
    t0 = tab[i0]
    return t0 + (tab[i1] - t0) * fr


def pad_note(L: np.ndarray, R: np.ndarray, f: float, amp: float, pan: float, t: np.ndarray, T: float,
             rng: np.random.Generator, dets=(-0.17, 0.0, 0.19),
             harm=(1.0, 0.30, 0.15, 0.075, 0.04, 0.02), vib_depth: float = 0.0009,
             vib_cycles: float = 5.0) -> None:
    """Warm detuned additive pad voice added into stereo buffers L, R."""
    fv = vib_cycles / T
    sinv = np.sin(TWO_PI * fv * t + rng.uniform(0, TWO_PI))
    for i, det in enumerate(dets):
        fd = fq(f + det, T)
        amps = [a for h, a in enumerate(harm, start=1) if h * fd <= 5200.0]
        phases = rng.uniform(0, TWO_PI, len(amps))
        tab = build_wavetable(amps, phases)
        beta_cycles = vib_depth * fd / fv / TWO_PI
        theta = fd * t + beta_cycles * sinv + rng.uniform(0, 1.0)
        y = wt_lookup(theta, tab)
        p = float(np.clip(pan + (i - len(dets) // 2) * 0.26, -1.0, 1.0))
        add_pan(L, R, y, p, amp / len(dets))


# formant tables for the choir-like pads (fc Hz, bandwidth Hz, gain)
FORMANTS = {
    "oo": ((330.0, 95.0, 1.00), (760.0, 140.0, 0.45), (2350.0, 280.0, 0.10)),
    "oh": ((470.0, 115.0, 1.00), (860.0, 150.0, 0.55), (2500.0, 280.0, 0.14)),
    "ah": ((680.0, 130.0, 1.00), (1120.0, 160.0, 0.62), (2600.0, 280.0, 0.22)),
    "eh": ((540.0, 120.0, 1.00), (1720.0, 200.0, 0.42), (2580.0, 280.0, 0.20)),
}


def formant_weight(f: float, formants) -> float:
    g = 0.035
    for fc, bw, gn in formants:
        g += gn * math.exp(-0.5 * ((f - fc) / bw) ** 2)
    return g


def choir_note(L: np.ndarray, R: np.ndarray, f0: float, amp: float, pan: float, t: np.ndarray, T: float,
               rng: np.random.Generator, vowel: str = "ah", dets=(-0.09, 0.07, -0.02),
               vib_cycles: float = 4.0, vib_depth: float = 0.0022) -> None:
    """Choir-like formant pad voice: harmonic series shaped by vowel formants."""
    formants = FORMANTS[vowel]
    fv = vib_cycles / T
    sinv = np.sin(TWO_PI * fv * t + rng.uniform(0, TWO_PI))
    for i, det in enumerate(dets):
        fd = fq(f0 + det, T)
        nh = int(5200.0 / fd)
        amps = [(1.0 / (h ** 1.05)) * formant_weight(h * fd, formants) for h in range(1, nh + 1)]
        amps[0] += 0.10  # keep a warm pitch anchor
        phases = rng.uniform(0, TWO_PI, len(amps))
        tab = build_wavetable(amps, phases)
        beta_cycles = vib_depth * fd / fv / TWO_PI
        theta = fd * t + beta_cycles * sinv + rng.uniform(0, 1.0)
        y = wt_lookup(theta, tab)
        p = float(np.clip(pan + (i - len(dets) // 2) * 0.30, -1.0, 1.0))
        add_pan(L, R, y, p, amp / len(dets))


# --------------------------------------------------------------------------
# Ambient 1: Gargantua (A minor, warm/dark, goosebumps)
# --------------------------------------------------------------------------
def make_ambient_gargantua() -> np.ndarray:
    T = 60.0
    N = int(T * SR)
    t = np.arange(N, dtype=np.float64) / SR
    rng = np.random.default_rng(20261226)
    L = np.zeros(N)
    R = np.zeros(N)

    # --- 1. Deep sub drone: A0/A1 with slow beating -------------------------
    sub_parts = [
        # (freq Hz, amp, pan, lfo cycles, phase)
        (27.50, 0.60, 0.0, 1.0, 0.3),
        (55.00, 0.95, 0.0, 2.0, 1.1),
        (55.20, 0.62, -0.25, 3.0, 2.0),     # 0.2 Hz beat against 55.00
        (54.80, 0.34, 0.25, 2.0, 4.0),
        (27.55, 0.28, 0.0, 1.0, 5.0),       # 0.05 Hz beat in the sub octave
        (82.42, 0.26, 0.15, 3.0, 0.7),      # E2 fifth, warm
        (110.0, 0.30, -0.15, 2.0, 2.2),     # A2
        (110.2, 0.16, 0.3, 2.0, 3.3),       # gentle beating A2
        (164.83, 0.09, -0.3, 3.0, 1.9),     # E3
    ]
    for f, a, pan, cyc, ph in sub_parts:
        lfo = 0.72 + 0.28 * np.sin(TWO_PI * (cyc / T) * t + ph)
        y = np.sin(TWO_PI * fq(f, T) * t + rng.uniform(0, TWO_PI)) * lfo
        add_pan(L, R, y, pan, a * 0.078)

    # --- 2. Warm evolving pad chords: Am(add9) - Fmaj7 - Dm9 - Em7 ----------
    chords = [
        # (root bass, [ (note, amp, pan) ... ], vowel-less warm additive)
        (110.00, [(110.00, 0.42, 0.0), (164.81, 0.34, -0.35), (220.00, 0.36, 0.3),
                  (261.63, 0.30, -0.15), (329.63, 0.28, 0.45), (493.88, 0.16, -0.5)]),
        (87.31, [(87.31, 0.46, 0.0), (130.81, 0.32, 0.3), (174.61, 0.34, -0.3),
                 (220.00, 0.32, 0.2), (261.63, 0.28, -0.45), (329.63, 0.24, 0.5)]),
        (73.42, [(73.42, 0.48, 0.0), (110.00, 0.32, -0.25), (146.83, 0.34, 0.3),
                 (174.61, 0.30, -0.4), (261.63, 0.26, 0.45), (329.63, 0.22, -0.1)]),
        (82.41, [(82.41, 0.46, 0.0), (123.47, 0.32, 0.3), (164.81, 0.34, -0.3),
                 (196.00, 0.30, 0.4), (246.94, 0.28, -0.45), (293.66, 0.24, 0.15)]),
    ]
    K = len(chords)
    for k, (_root, notes) in enumerate(chords):
        env = section_envelope(N, k, K, overlap=0.30)
        env = env * (0.84 + 0.16 * np.sin(TWO_PI * (2.0 / T) * t + rng.uniform(0, TWO_PI)))
        cL = np.zeros(N)
        cR = np.zeros(N)
        for f, a, pan in notes:
            pad_note(cL, cR, f, a, pan, t, T, rng)
        # airy movement inside each chord
        add_pan(L, R, cL * env, -0.5, 0.155)
        add_pan(L, R, cR * env, 0.5, 0.155)

    # --- 3. Solar wind: airy filtered noise ---------------------------------
    wind_lo = periodic_noise(N, rng, lognorm_shape(420.0, 1.0))
    wind_lo2 = periodic_noise(N, rng, lognorm_shape(430.0, 1.0))
    env_lo = 0.55 + 0.30 * np.sin(TWO_PI * (2.0 / T) * t + 0.4) + 0.15 * np.sin(TWO_PI * (5.0 / T) * t + 1.3)
    add_pan(L, R, wind_lo * env_lo, -0.6, 0.050)
    add_pan(L, R, wind_lo2 * env_lo, 0.6, 0.050)

    wind_hi = periodic_noise(N, rng, lognorm_shape(2200.0, 1.1))
    wind_hi2 = periodic_noise(N, rng, lognorm_shape(2400.0, 1.1))
    env_hi = np.clip(0.45 + 0.35 * np.sin(TWO_PI * (3.0 / T) * t + 1.0) + 0.20 * np.sin(TWO_PI * (7.0 / T) * t + 2.1), 0.05, None)
    add_pan(L, R, wind_hi * env_hi, -0.8, 0.034)
    add_pan(L, R, wind_hi2 * env_hi, 0.8, 0.034)

    # --- 4. Distant shimmer / high bell overtones ---------------------------
    bells_L = np.zeros(N)
    bells_R = np.zeros(N)
    # A minor pentatonic across high octaves
    scale = [880.00, 1046.50, 1174.66, 1318.51, 1567.98, 1760.00, 2093.00, 2349.32, 2637.02]
    motif_times = [
        # (time s, scale index, amp, decay s, pan)  -- gentle phrase per 15 s bar
        (1.9, 0, 0.60, 1.7, -0.45), (3.6, 3, 0.48, 1.5, 0.35), (5.3, 4, 0.42, 1.6, 0.65),
        (8.9, 2, 0.50, 1.8, -0.25), (10.9, 1, 0.40, 1.4, 0.50), (13.1, 0, 0.36, 1.9, -0.6),
        (16.2, 8, 0.34, 1.5, 0.4), (17.9, 4, 0.52, 1.9, -0.35), (20.4, 3, 0.46, 1.6, 0.25),
        (23.2, 5, 0.42, 1.8, 0.6), (25.8, 7, 0.34, 1.4, -0.55), (28.4, 4, 0.40, 1.7, -0.1),
        (31.6, 1, 0.52, 1.8, 0.45), (33.4, 4, 0.44, 1.6, -0.5), (35.9, 2, 0.48, 1.9, 0.2),
        (38.7, 0, 0.40, 1.7, -0.35), (41.2, 3, 0.36, 1.5, 0.55), (44.0, 5, 0.38, 1.8, -0.15),
        (46.4, 4, 0.54, 2.0, -0.4), (48.9, 2, 0.46, 1.6, 0.35), (51.3, 1, 0.42, 1.8, 0.6),
        (54.1, 0, 0.48, 1.9, -0.25), (56.6, 5, 0.38, 1.6, 0.1), (58.7, 4, 0.34, 1.5, -0.5),
    ]
    for tt, si, a, dec, pan in motif_times:
        f = scale[si]
        w = bell(f, max(dec * 2.6, 2.4), rng, decay=dec, attack=0.008)
        gl, gr = pan_gains(pan)
        st = int(tt * SR)
        idx = (st + np.arange(len(w))) % N
        bells_L[idx] += w * (gl * a * 0.088)
        bells_R[idx] += w * (gr * a * 0.088)
    # very quiet high halo of two slow-beating high partials (12 cycles / loop)
    for f, a, pan in [(1760.0, 0.021, -0.4), (1760.4, 0.017, 0.4), (2637.0, 0.011, 0.2), (2636.3, 0.010, -0.2)]:
        lfo = 0.5 + 0.5 * np.sin(TWO_PI * (3.0 / T) * t + rng.uniform(0, TWO_PI))
        y = np.sin(TWO_PI * fq(f, T) * t + rng.uniform(0, TWO_PI)) * lfo
        add_pan(L, R, y, pan, a)
    L += bells_L
    R += bells_R

    # --- 5. Subtle slow pulse (24 soft heart-thumps over the loop) ----------
    pulse_period = T / 24.0  # 2.5 s
    pn = int(0.9 * SR)
    pt = np.arange(pn) / SR
    for i in range(24):
        f_start, f_end = 74.0, 51.0
        sweep = f_end + (f_start - f_end) * np.exp(-pt / 0.07)
        ph = TWO_PI * np.cumsum(sweep) / SR
        amp_env = (1.0 - np.exp(-pt / 0.018)) * np.exp(-pt / 0.20)
        thump = np.sin(ph) * amp_env
        thump += 0.18 * np.sin(2.0 * ph) * amp_env * np.exp(-pt / 0.08)
        fade_edges(thump, 0.0, 0.25)
        strength = 1.0 if i % 2 == 0 else 0.78
        st = int(round(i * pulse_period * SR))
        idx = (st + np.arange(pn)) % N
        L[idx] += thump * 0.060 * strength
        R[idx] += thump * 0.060 * strength

    # slow global breathing (1 cycle per loop, 18% depth)
    breath = 0.86 + 0.14 * np.sin(TWO_PI * (2.0 / T) * t - 0.6)
    L *= breath
    R *= breath

    # --- 6. Circular reverb (spacious, lows stay dry) -----------------------
    send_L = circular_reverb(L, make_ir(N, rng, rt60=5.2, predelay=0.03, lp_hz=4800.0, hp_hz=180.0))
    send_R = circular_reverb(R, make_ir(N, rng, rt60=5.2, predelay=0.035, lp_hz=4800.0, hp_hz=180.0))
    # normalise wet energy to a fixed fraction of the dry signal
    wet_scale = (rms(np.stack([L, R])) * 0.30) / max(rms(np.stack([send_L, send_R])), 1e-9)
    L = L + send_L * wet_scale
    R = R + send_R * wet_scale

    return finish_ambient(np.stack([L, R]), target_rms_db=-17.5, ceiling=0.84)


# --------------------------------------------------------------------------
# Ambient 2: Event Horizon (D minor, ethereal, weightless)
# --------------------------------------------------------------------------
def make_ambient_event_horizon() -> np.ndarray:
    T = 60.0
    N = int(T * SR)
    t = np.arange(N, dtype=np.float64) / SR
    rng = np.random.default_rng(770451)
    L = np.zeros(N)
    R = np.zeros(N)

    # --- 1. Low rumble + D drone --------------------------------------------
    rum1 = periodic_noise(N, rng, lognorm_shape(40.0, 0.85))
    rum2 = periodic_noise(N, rng, lognorm_shape(42.0, 0.85))
    env_r = 0.62 + 0.25 * np.sin(TWO_PI * (1.0 / T) * t + 0.2) + 0.13 * np.sin(TWO_PI * (3.0 / T) * t + 1.7)
    env_r = np.clip(env_r, 0.1, None)
    add_pan(L, R, rum1 * env_r, -0.5, 0.055)
    add_pan(L, R, rum2 * env_r, 0.5, 0.055)

    drone = [
        (36.72, 0.55, 0.0, 1.0, 0.2),      # D1
        (36.87, 0.28, 0.0, 2.0, 1.9),      # 0.15 Hz beat
        (73.42, 0.62, 0.0, 2.0, 0.9),      # D2
        (73.57, 0.30, 0.2, 3.0, 2.5),      # beat
        (110.00, 0.26, -0.25, 2.0, 4.1),   # A2
        (146.83, 0.14, 0.25, 3.0, 1.1),    # D3
    ]
    for f, a, pan, cyc, ph in drone:
        lfo = 0.70 + 0.30 * np.sin(TWO_PI * (cyc / T) * t + ph)
        y = np.sin(TWO_PI * fq(f, T) * t + rng.uniform(0, TWO_PI)) * lfo
        add_pan(L, R, y, pan, a * 0.092)

    # --- 2. Choir-like formant pads: Dm(add9) - Bbmaj7 - Fmaj9 - Asus4(add9)
    choir_chords = [
        ("ah", [(146.83, 0.36, -0.35), (220.00, 0.34, 0.30), (329.63, 0.28, -0.55),
                (349.23, 0.28, 0.50), (440.00, 0.24, 0.05)]),
        ("oo", [(116.54, 0.42, 0.0), (174.61, 0.34, -0.30), (220.00, 0.30, 0.40),
                (293.66, 0.30, -0.45), (349.23, 0.26, 0.45)]),
        ("oh", [(174.61, 0.36, -0.25), (261.63, 0.32, 0.35), (329.63, 0.28, -0.5),
                (392.00, 0.28, 0.5), (440.00, 0.24, 0.0)]),
        ("eh", [(110.00, 0.42, 0.0), (164.81, 0.32, 0.3), (246.94, 0.28, -0.4),
                (293.66, 0.28, 0.45), (329.63, 0.26, -0.2)]),
    ]
    K = len(choir_chords)
    for k, (vowel, notes) in enumerate(choir_chords):
        env = section_envelope(N, k, K, overlap=0.34)
        env = env * (0.84 + 0.16 * np.sin(TWO_PI * (2.0 / T) * t + rng.uniform(0, TWO_PI)))
        cL = np.zeros(N)
        cR = np.zeros(N)
        for f, a, pan in notes:
            choir_note(cL, cR, f, a, pan, t, T, rng, vowel=vowel)
        add_pan(L, R, cL * env, -0.45, 0.190)
        add_pan(L, R, cR * env, 0.45, 0.190)

    # --- 3. Slow tides: breathing air noise ----------------------------------
    tide_mid = periodic_noise(N, rng, lognorm_shape(900.0, 1.2))
    tide_mid2 = periodic_noise(N, rng, lognorm_shape(950.0, 1.2))
    env_t = np.clip(0.42 + 0.34 * np.sin(TWO_PI * (2.0 / T) * t + 0.8) + 0.24 * np.sin(TWO_PI * (5.0 / T) * t + 2.4), 0.04, None)
    add_pan(L, R, tide_mid * env_t, -0.7, 0.042)
    add_pan(L, R, tide_mid2 * env_t, 0.7, 0.042)

    air = periodic_noise(N, rng, lognorm_shape(5600.0, 0.9))
    air2 = periodic_noise(N, rng, lognorm_shape(5900.0, 0.9))
    env_a = np.clip(0.45 + 0.35 * np.sin(TWO_PI * (3.0 / T) * t + 1.9) + 0.20 * np.sin(TWO_PI * (7.0 / T) * t + 0.3), 0.05, None)
    add_pan(L, R, air * env_a, -0.8, 0.022)
    add_pan(L, R, air2 * env_a, 0.8, 0.022)

    # --- 4. Weightless glass tones + faint sparkles --------------------------
    D_MINOR_HIGH = [587.33, 698.46, 880.00, 1046.50, 1174.66, 1396.91, 1760.00, 2093.00, 2349.32, 2637.02]
    glass_events = [
        # (start s, dur s, scale idx, amp, pan)
        (0.5, 9.0, 4, 0.50, -0.4), (6.0, 8.0, 6, 0.36, 0.45), (12.5, 9.0, 3, 0.40, 0.1),
        (15.5, 9.0, 1, 0.48, -0.3), (21.0, 8.0, 5, 0.38, 0.5), (27.0, 9.0, 2, 0.40, -0.15),
        (30.5, 9.0, 3, 0.50, 0.35), (36.0, 8.0, 6, 0.36, -0.5), (42.0, 9.0, 4, 0.44, 0.2),
        (45.5, 9.0, 0, 0.46, -0.35), (51.0, 8.0, 5, 0.38, 0.45), (54.5, 7.5, 2, 0.42, 0.0),
    ]
    for st_s, dur, si, a, pan in glass_events:
        w = glass_tone(D_MINOR_HIGH[si], dur, rng, attack=dur * 0.35, release=dur * 0.5)
        st = int(st_s * SR)
        idx = (st + np.arange(len(w))) % N
        gl, gr = pan_gains(pan)
        L[idx] += w * (gl * a * 0.088)
        R[idx] += w * (gr * a * 0.088)

    # sparse soft star pings (tiny bells, very quiet, long gaps)
    ping_times = [(4.4, 6, 0.5, -0.6), (11.2, 8, 0.4, 0.55), (19.0, 7, 0.45, -0.3), (25.3, 9, 0.35, 0.6),
                  (34.2, 5, 0.45, -0.55), (40.6, 8, 0.4, 0.4), (49.3, 6, 0.45, -0.2), (57.4, 9, 0.36, 0.6)]
    for tt, si, a, pan in ping_times:
        w = bell(D_MINOR_HIGH[si], 2.2, rng, decay=0.75, attack=0.015)
        st = int(tt * SR)
        idx = (st + np.arange(len(w))) % N
        gl, gr = pan_gains(pan)
        L[idx] += w * (gl * a * 0.058)
        R[idx] += w * (gr * a * 0.058)

    # --- 5. Slow global swell (2 cycles per loop) -----------------------------
    swell = 0.84 + 0.16 * np.sin(TWO_PI * (2.0 / T) * t + 0.9)
    L *= swell
    R *= swell

    # --- 6. Deep circular reverb ---------------------------------------------
    send_L = circular_reverb(L, make_ir(N, rng, rt60=6.2, predelay=0.04, lp_hz=5200.0, hp_hz=200.0))
    send_R = circular_reverb(R, make_ir(N, rng, rt60=6.2, predelay=0.045, lp_hz=5200.0, hp_hz=200.0))
    wet_scale = (rms(np.stack([L, R])) * 0.38) / max(rms(np.stack([send_L, send_R])), 1e-9)
    L = L + send_L * wet_scale
    R = R + send_R * wet_scale

    return finish_ambient(np.stack([L, R]), target_rms_db=-18.0, ceiling=0.84)


def finish_ambient(st: np.ndarray, target_rms_db: float, ceiling: float) -> np.ndarray:
    """Master a stereo loop: remove DC, normalise RMS, soft-limit peaks."""
    st = st - st.mean(axis=1, keepdims=True)
    # remove any sub-20 Hz DC-ish drift with a gentle high-pass (circular FFT)
    n = st.shape[1]
    f = np.fft.rfftfreq(n, 1.0 / SR)
    hp = (f / 18.0) ** 2 / np.sqrt(1.0 + (f / 18.0) ** 4)
    for c in range(st.shape[0]):
        st[c] = np.fft.irfft(np.fft.rfft(st[c]) * hp, n)
    r = rms(st)
    st = st * (db_to_lin(target_rms_db) / max(r, 1e-12))
    pk = peak(st)
    if pk > ceiling:
        # smooth soft-knee limiter: tanh above knee, preserves low-level signal
        knee = ceiling * 0.72
        a = np.abs(st)
        over = a > knee
        lim = np.where(over, np.sign(st) * (knee + (ceiling - knee) * np.tanh((a - knee) / (ceiling - knee))), st)
        st = lim
        r = rms(st)
        # restore RMS after limiting (but never exceed the ceiling)
        gain = db_to_lin(target_rms_db) / max(r, 1e-12)
        gain = min(gain, ceiling / max(peak(st), 1e-12))
        st = st * gain
        if peak(st) > ceiling:
            st = np.tanh(st / ceiling) * ceiling
    return st.astype(np.float32)


# --------------------------------------------------------------------------
# SFX (mono)
# --------------------------------------------------------------------------
def sfx_buffer(dur: float) -> tuple[np.ndarray, np.ndarray]:
    n = int(round(dur * SR))
    return np.arange(n) / SR, np.zeros(n)


def sfx_finish(x: np.ndarray, dur: float, peak_target: float = 0.80, fade_in: float = 0.003,
               fade_out: float = 0.03) -> np.ndarray:
    n = int(round(dur * SR))
    if len(x) < n:
        x = np.pad(x, (0, n - len(x)))
    x = x[:n].astype(np.float64)
    x = x - np.mean(x)
    fade_edges(x, fade_in, fade_out)
    pk = peak(x)
    if pk > 0:
        x = x * (peak_target / pk)
    return x.astype(np.float32)


def thump(t: np.ndarray, f_start: float, f_end: float, tau_sweep: float, attack: float, decay: float) -> np.ndarray:
    sweep = f_end + (f_start - f_end) * np.exp(-t / tau_sweep)
    ph = TWO_PI * np.cumsum(sweep) / SR
    return np.sin(ph) * (1.0 - np.exp(-t / attack)) * np.exp(-t / decay)


def sfx_click() -> np.ndarray:
    """0.22 s soft UI tick / gravitational thump."""
    dur = 0.22
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(101)
    low = thump(t, 128.0, 54.0, 0.045, 0.004, 0.050)
    low += 0.22 * thump(t, 256.0, 108.0, 0.03, 0.003, 0.028)
    tick = band_noise(len(t), rng, 1400.0, 4200.0) * np.exp(-t / 0.006) * (1.0 - np.exp(-t / 0.0008))
    x += low + 0.10 * tick
    return sfx_finish(x, dur, 0.78, 0.002, 0.04)


def sfx_select() -> np.ndarray:
    """0.32 s gentle two-note chime (A5 + E6)."""
    dur = 0.32
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(102)
    b1 = bell(880.0, dur, rng, decay=0.085, attack=0.004,
              partials=((1.0, 1.0, 1.0), (2.0, 0.22, 0.6), (3.0, 0.08, 0.35)))
    b2 = bell(1318.51, dur, rng, decay=0.105, attack=0.006,
              partials=((1.0, 1.0, 1.0), (2.0, 0.18, 0.6), (3.01, 0.06, 0.3)))
    x += 0.80 * b1
    shift = int(0.045 * SR)
    x[shift:] += 0.62 * b2[: len(x) - shift]
    # tiny warm body
    x += 0.18 * thump(t, 220.0, 196.0, 0.05, 0.008, 0.08)
    return sfx_finish(x, dur, 0.76, 0.003, 0.06)


def sfx_open() -> np.ndarray:
    """0.72 s airy whoosh / riser."""
    dur = 0.72
    n = int(round(dur * SR))
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(103)
    fc = 280.0 * (2800.0 / 280.0) ** (np.clip(t / 0.60, 0, 1) ** 1.25)
    air = analytic_sweep(n, rng, fc, bw_hz=fc * 0.55)
    env = (np.clip(t / 0.42, 0, 1) ** 2.2) * np.exp(-np.clip(t - 0.42, 0, None) / 0.075)
    env *= 1.0 - 0.25 * np.clip(t / dur, 0, 1)
    x += air * env
    # soft rising tone underneath
    rise = 196.0 * (440.0 / 196.0) ** np.clip(t / 0.55, 0, 1)
    ph = TWO_PI * np.cumsum(rise) / SR
    tone = np.sin(ph) * (np.clip(t / 0.45, 0, 1) ** 2) * np.exp(-np.clip(t - 0.48, 0, None) / 0.09)
    x += 0.28 * tone
    return sfx_finish(x, dur, 0.74, 0.006, 0.08)


def sfx_create() -> np.ndarray:
    """0.95 s bright star 'ding' with shimmer."""
    dur = 0.95
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(104)
    # main bell pair (E6 + B6) with sparkle partials
    x += 0.85 * bell(1318.51, dur, rng, decay=0.24, attack=0.004)
    x += 0.42 * bell(1975.53, dur, rng, decay=0.17, attack=0.004)
    x += 0.22 * bell(2637.02, dur, rng, decay=0.10, attack=0.003,
                     partials=((1.0, 1.0, 1.0), (2.0, 0.2, 0.5)))
    # quick upward sparkle run
    for i, (f, tt) in enumerate([(1760.0, 0.05), (2637.02, 0.11), (3520.0, 0.17), (4186.0, 0.23)]):
        w = bell(f, 0.55, rng, decay=0.085 + 0.01 * i, attack=0.003,
                 partials=((1.0, 1.0, 1.0), (2.0, 0.15, 0.5)))
        st = int(tt * SR)
        seg = w[: len(x) - st]
        x[st: st + len(seg)] += (0.30 - 0.045 * i) * seg
    # airy shimmer swell
    shim = band_noise(len(t), rng, 5200.0, 11000.0) * (1.0 - np.exp(-t / 0.05)) * np.exp(-t / 0.26)
    shim *= 0.8 + 0.2 * np.sin(TWO_PI * 17.0 * t)
    x += 0.075 * shim
    # soft low bloom
    x += 0.20 * thump(t, 220.0, 196.0, 0.08, 0.01, 0.16)
    return sfx_finish(x, dur, 0.82, 0.003, 0.10)


def sfx_supernova() -> np.ndarray:
    """2.6 s deep boom + bright expanding shimmer."""
    dur = 2.6
    n = int(round(dur * SR))
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(105)
    # deep boom with downward pitch sweep and warm saturation
    boom = thump(t, 96.0, 31.0, 0.55, 0.012, 0.62)
    boom += 0.55 * thump(t, 62.0, 36.0, 0.4, 0.02, 0.8)
    boom = np.tanh(boom * 1.35) / 1.35
    x += 1.05 * boom
    # ignition crack
    crack = band_noise(n, rng, 500.0, 6500.0) * (1.0 - np.exp(-t / 0.002)) * np.exp(-t / 0.045)
    x += 0.22 * crack
    # sub rumble
    rum = band_noise(n, rng, 35.0, 220.0) * (1.0 - np.exp(-t / 0.05)) * np.exp(-t / 0.85)
    x += 0.32 * rum
    # bright expanding shimmer: sweeping noise + high glass cluster
    env_sh = (np.clip(t / 0.42, 0, 1) ** 1.8) * np.exp(-np.clip(t - 0.42, 0, None) / 0.62)
    fc = 900.0 + 4200.0 * (1.0 - np.exp(-t / 0.5))
    sh1 = analytic_sweep(n, rng, fc, bw_hz=1500.0)
    sh2 = analytic_sweep(n, rng, fc * 1.31, bw_hz=1900.0)
    trem = 0.82 + 0.18 * np.sin(TWO_PI * (5.0 + 9.0 * np.clip(t / 1.2, 0, 1)) * t)
    x += 0.20 * (sh1 * 0.6 + sh2 * 0.4) * env_sh * trem
    for f, a, tt, dec in [(587.33, 0.26, 0.10, 0.9), (880.0, 0.22, 0.17, 0.85), (1174.66, 0.18, 0.25, 0.8),
                          (1760.0, 0.14, 0.34, 0.75), (2349.32, 0.10, 0.44, 0.7), (3520.0, 0.065, 0.55, 0.6)]:
        w = bell(f, 2.1, rng, decay=dec, attack=0.02)
        st = int(tt * SR)
        seg = w[: len(x) - st]
        x[st: st + len(seg)] += a * seg
    return sfx_finish(x, dur, 0.84, 0.004, 0.35)


def sfx_portal() -> np.ndarray:
    """1.6 s swirling whoosh / riser with arrival ping."""
    dur = 1.6
    n = int(round(dur * SR))
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(106)
    # swirling band noise: centre rises then settles, swirl tremolo accelerates
    fc = 220.0 * (2100.0 / 220.0) ** np.sin(np.clip(t / 1.25, 0, 1) * np.pi * 0.62)
    sw1 = analytic_sweep(n, rng, fc, bw_hz=520.0)
    sw2 = analytic_sweep(n, rng, fc * 1.5, bw_hz=380.0)
    rate = 3.5 + 7.5 * np.clip(t / 1.1, 0, 1)
    swirl = 0.5 + 0.5 * np.sin(TWO_PI * np.cumsum(rate) / SR)
    swirl = 0.25 + 0.75 * swirl ** 1.6
    env = (np.clip(t / 0.85, 0, 1) ** 2.0) * np.exp(-np.clip(t - 0.85, 0, None) / 0.20)
    x += (0.72 * sw1 + 0.42 * sw2) * swirl * env
    # two rising detuned tone layers
    f_a = 110.0 * (220.0 / 110.0) ** np.clip(t / 0.95, 0, 1) ** 1.4
    f_b = 165.0 * (330.0 / 165.0) ** np.clip(t / 0.95, 0, 1) ** 1.4
    ph_a = TWO_PI * np.cumsum(f_a) / SR
    ph_b = TWO_PI * np.cumsum(f_b) / SR
    env_t = (np.clip(t / 0.8, 0, 1) ** 2.2) * np.exp(-np.clip(t - 0.85, 0, None) / 0.14)
    tones = (np.sin(ph_a) + 0.35 * np.sin(2 * ph_a) + 0.55 * np.sin(ph_b + 0.6 * np.sin(TWO_PI * 6.0 * t)))
    x += 0.30 * tones * env_t * (0.7 + 0.3 * np.sin(TWO_PI * 5.0 * t + 1.0))
    # arrival ping
    ping = bell(1174.66, 0.6, rng, decay=0.14, attack=0.006)
    ping += 0.5 * bell(1760.0, 0.6, rng, decay=0.11, attack=0.006)
    st = int(0.98 * SR)
    seg = ping[: len(x) - st]
    x[st: st + len(seg)] += 0.30 * seg
    return sfx_finish(x, dur, 0.82, 0.006, 0.22)


def sfx_unlock() -> np.ndarray:
    """1.15 s warm rising D major chord."""
    dur = 1.15
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(107)
    notes = [(146.83, 0.00, 0.50), (220.0, 0.07, 0.34), (293.66, 0.13, 0.40),
             (369.99, 0.20, 0.36), (440.0, 0.26, 0.32), (587.33, 0.32, 0.26)]
    for f, tt, a in notes:
        st = int(tt * SR)
        tt_arr = t[: len(t) - st]
        env = (1.0 - np.exp(-tt_arr / 0.05)) * np.exp(-tt_arr / 0.62)
        # warm additive voice: fundamental + soft harmonics
        y = np.sin(TWO_PI * f * tt_arr + rng.uniform(0, TWO_PI))
        y += 0.30 * np.sin(TWO_PI * 2 * f * tt_arr + rng.uniform(0, TWO_PI)) * np.exp(-tt_arr / 0.35)
        y += 0.12 * np.sin(TWO_PI * 3 * f * tt_arr + rng.uniform(0, TWO_PI)) * np.exp(-tt_arr / 0.22)
        y += 0.25 * np.sin(TWO_PI * (f + 0.6) * tt_arr + rng.uniform(0, TWO_PI)) * np.exp(-tt_arr / 0.6)
        x[st:] += a * y * env
    # soft breathy shimmer on top
    shim = band_noise(len(t), rng, 3000.0, 8000.0) * (1.0 - np.exp(-t / 0.12)) * np.exp(-t / 0.34)
    x += 0.035 * shim
    return sfx_finish(x, dur, 0.80, 0.004, 0.28)


def sfx_deny() -> np.ndarray:
    """0.38 s low muted double-thud (soft, not annoying)."""
    dur = 0.38
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(108)
    n = len(t)
    for tt, f0, f1, a in [(0.0, 104.0, 68.0, 1.0), (0.155, 94.0, 60.0, 0.82)]:
        st = int(tt * SR)
        seg_t = t[: n - st]
        th = thump(seg_t, f0, f1, 0.035, 0.006, 0.055)
        th = th + 0.14 * thump(seg_t, f0 * 2, f1 * 2, 0.03, 0.006, 0.03)
        x[st:] += a * th
    # very soft low-passed air so it feels muted
    soft = band_noise(n, rng, 120.0, 520.0) * (1 - np.exp(-t / 0.01)) * np.exp(-t / 0.16)
    x += 0.08 * soft
    return sfx_finish(x, dur, 0.74, 0.004, 0.08)


def sfx_whoosh() -> np.ndarray:
    """0.82 s camera fly-by air."""
    dur = 0.82
    n = int(round(dur * SR))
    t, x = sfx_buffer(dur)
    rng = np.random.default_rng(109)
    u = t / dur
    # centre frequency: rises to a pass-by peak near 38% then falls away
    peak_u, width = 0.38, 0.30
    bell_u = np.exp(-0.5 * ((u - peak_u) / width) ** 2)
    fc = 300.0 * (2400.0 / 300.0) ** bell_u
    env = np.clip(bell_u, 0, 1) ** 1.7
    # asymmetric doppler-ish: slightly earlier rise, longer tail
    env *= np.where(u < peak_u, 0.75 + 0.25 * (u / peak_u), 1.0 - 0.35 * (u - peak_u) / (1 - peak_u))
    a = analytic_sweep(n, rng, fc, bw_hz=620.0)
    b = analytic_sweep(n, rng, fc * 0.55, bw_hz=380.0)
    x += (0.80 * a + 0.45 * b) * env
    # subtle airy top layer
    air = band_noise(n, rng, 4200.0, 9000.0) * bell_u ** 2
    x += 0.06 * air
    return sfx_finish(x, dur, 0.76, 0.008, 0.12)


def sfx_pulse() -> np.ndarray:
    """0.20 s soft heartbeat pulse."""
    dur = 0.20
    t, x = sfx_buffer(dur)
    p = thump(t, 66.0, 56.0, 0.06, 0.016, 0.052)
    p += 0.16 * thump(t, 132.0, 112.0, 0.05, 0.016, 0.032)
    x += p
    return sfx_finish(x, dur, 0.72, 0.004, 0.05)


SFX_BUILDERS = [
    ("click.wav", sfx_click),
    ("select.wav", sfx_select),
    ("open.wav", sfx_open),
    ("create.wav", sfx_create),
    ("supernova.wav", sfx_supernova),
    ("portal.wav", sfx_portal),
    ("unlock.wav", sfx_unlock),
    ("deny.wav", sfx_deny),
    ("whoosh.wav", sfx_whoosh),
    ("pulse.wav", sfx_pulse),
]


# --------------------------------------------------------------------------
# Reporting
# --------------------------------------------------------------------------
def describe(path: str) -> dict:
    x, sr, ch = read_wav(path)
    n = x.shape[-1]
    info = {
        "file": os.path.basename(path),
        "sr": sr,
        "ch": ch,
        "dur": n / sr,
        "peak": peak(x),
        "rms_db": rms_db(x),
        "bytes": os.path.getsize(path),
    }
    xs = x if ch == 2 else x[None, :]
    # sample-to-sample step across the loop seam vs the normal step statistics
    seams = np.abs(xs[:, 0] - xs[:, -1])
    steps = np.abs(np.diff(xs, axis=1))
    curv = np.abs(np.diff(xs, n=2, axis=1))
    seam_curv = np.abs(xs[:, 0] - 2.0 * xs[:, -1] + xs[:, -2])
    info["seam_step"] = float(seams.max())
    info["step_mean"] = float(steps.mean())
    info["step_p999"] = float(np.percentile(steps, 99.9))
    info["seam_curv"] = float(seam_curv.max())
    info["curv_p999"] = float(np.percentile(curv, 99.9))
    info["seam_ok"] = bool(info["seam_step"] <= info["step_p999"] and info["seam_curv"] <= info["curv_p999"])
    return info


def print_report(files: list[str]) -> None:
    print(f"{'file':26s} {'ch':>2s} {'dur s':>7s} {'peak':>6s} {'RMS dBFS':>9s} {'size KB':>8s}  seam-check")
    for f in files:
        if not os.path.exists(f):
            print(f"{os.path.basename(f):26s} MISSING")
            continue
        d = describe(f)
        if d["ch"] == 2:
            extra = (f"seam step={d['seam_step']:.4f} (p99.9 step={d['step_p999']:.4f}), "
                     f"seam curvature={d['seam_curv']:.4f} (p99.9={d['curv_p999']:.4f}) -> "
                     f"{'SEAMLESS' if d['seam_ok'] else 'CHECK'}")
        else:
            extra = f"start/end={d['seam_step']:.5f} -> {'clean fade' if d['seam_step'] < 1e-3 else 'CHECK'}"
        print(f"{d['file']:26s} {d['ch']:2d} {d['dur']:7.3f} {d['peak']:6.3f} {d['rms_db']:9.2f} {d['bytes']/1024:8.1f}  {extra}")


def spectral_balance(x: np.ndarray, sr: int = SR) -> str:
    """Return energy share in 4 bands for a stereo/mono signal."""
    mono = x.mean(axis=0) if x.ndim == 2 else x
    X = np.abs(np.fft.rfft(mono)) ** 2
    f = np.fft.rfftfreq(len(mono), 1.0 / sr)
    tot = X.sum()
    bands = [(0, 60), (60, 250), (250, 2000), (2000, sr / 2)]
    parts = []
    for lo, hi in bands:
        e = X[(f >= lo) & (f < hi)].sum() / tot * 100.0
        parts.append(f"{lo}-{hi}Hz:{e:4.1f}%")
    return "  ".join(parts)


def main() -> int:
    ap = argparse.ArgumentParser(description="Generate QUAZAR audio assets")
    ap.add_argument("--check", action="store_true", help="only print stats of existing files")
    args = ap.parse_args()

    os.makedirs(OUT_DIR, exist_ok=True)
    ambient_files = [
        os.path.join(OUT_DIR, "ambient_gargantua.wav"),
        os.path.join(OUT_DIR, "ambient_event_horizon.wav"),
    ]
    sfx_files = [os.path.join(OUT_DIR, name) for name, _ in SFX_BUILDERS]

    if not args.check:
        t0 = time.time()
        print("Synthesising ambient_gargantua.wav ...")
        g = make_ambient_gargantua()
        write_wav(ambient_files[0], g)
        print("  balance:", spectral_balance(g.astype(np.float64)))
        print("Synthesising ambient_event_horizon.wav ...")
        e = make_ambient_event_horizon()
        write_wav(ambient_files[1], e)
        print("  balance:", spectral_balance(e.astype(np.float64)))
        for name, fn in SFX_BUILDERS:
            x = fn()
            write_wav(os.path.join(OUT_DIR, name), x)
            print(f"Synthesising {name} ... {len(x)/SR:.3f}s")
        print(f"done in {time.time() - t0:.1f}s\n")

    for f in ambient_files:
        if os.path.exists(f):
            x, sr, ch = read_wav(f)
            print(f"{os.path.basename(f)}: {x.shape[-1]/sr:.2f}s, balance: {spectral_balance(x)}")
    print()
    print_report(ambient_files + sfx_files)
    return 0


if __name__ == "__main__":
    sys.exit(main())
