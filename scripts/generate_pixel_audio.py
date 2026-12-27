#!/usr/bin/env python3
"""
QUAZAR Pixel Edition -- chiptune audio generator (original synthesis only).

Generates, using only numpy + the standard library `wave` module:
  assets/audio/ambient_singularity.wav   36-48 s seamless stereo loop (cozy pixel-space chiptune)
  assets/audio/ambient_nebula.wav        36-48 s seamless stereo loop (darker synthwave / harmon. minor)
  assets/audio/{click,hover,select,open,create,supernova,portal,unlock,deny,whoosh,
                pulse,error,save}.wav    short mono chiptune SFX

Format: 44.1 kHz, 16-bit PCM WAV.  No samples, no external content -- every sound is
synthesised from oscillators, envelopes, filtered noise and circular (loop-safe)
delay / reverb whose impulse responses and echoes wrap around the loop boundary,
so the two music loops are mathematically seamless.

Usage:  python3 scripts/generate_pixel_audio.py
"""
from __future__ import annotations

import math
import os
import wave

import numpy as np

SR = 44100
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
AUDIO_DIR = os.path.join(ROOT, "assets", "audio")

TWO_PI = 2.0 * math.pi
DEBUG = bool(os.environ.get("QUAZAR_AUDIO_DEBUG"))


def dbg(name, buf):
    """Print bus loudness / brightness when QUAZAR_AUDIO_DEBUG=1."""
    if not DEBUG:
        return
    x = np.asarray(buf, dtype=np.float64)
    mono = x.mean(axis=1) if x.ndim == 2 else x
    n = len(mono)
    S = np.abs(np.fft.rfft(mono)) ** 2
    f = np.fft.rfftfreq(n, 1.0 / SR)
    tot = max(float(S.sum()), 1e-20)
    cent = float((S * f).sum() / tot)
    hi = float(S[f >= 1000.0].sum() / tot * 100.0)
    print(f"  [bus] {name:<8} rms {20 * math.log10(max(rms(x), 1e-12)):6.1f} dB  peak {np.abs(x).max():.3f}"
          f"  centroid {cent:6.0f} Hz  >1k {hi:4.1f}%")


# --------------------------------------------------------------------------
# Basic helpers
# --------------------------------------------------------------------------
def hz(midi_note: float) -> float:
    return 440.0 * (2.0 ** ((midi_note - 69.0) / 12.0))


def db_to_lin(db: float) -> float:
    return 10.0 ** (db / 20.0)


def rms(x) -> float:
    return float(np.sqrt(np.mean(np.square(x))))


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def write_wav(path, data, stereo=False):
    """data: float array in [-1, 1]; shape (N,) mono or (N,2) stereo."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    x = np.asarray(data, dtype=np.float64)
    # subtle TPDF dither before 16-bit quantisation
    dither = (np.random.default_rng(12345).random(x.shape) - np.random.default_rng(54321).random(x.shape)) / 32768.0
    x = np.clip(x + dither, -1.0, 1.0)
    pcm = np.round(x * 32767.0).astype("<i2")
    ch = 2 if stereo else 1
    with wave.open(path, "wb") as w:
        w.setnchannels(ch)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


# --------------------------------------------------------------------------
# Oscillators & envelopes (phase-driven, so frequency may be an array)
# --------------------------------------------------------------------------
def phase_of(freq, n, phase0=0.0):
    if np.isscalar(freq):
        return np.arange(n, dtype=np.float64) * (freq / SR) + phase0
    return np.cumsum(np.asarray(freq, dtype=np.float64)) / SR + phase0


def osc_pulse(ph, duty=0.5):
    return np.where((ph % 1.0) < duty, 1.0, -1.0)


def osc_tri(ph):
    p = ph % 1.0
    return 4.0 * np.abs(p - 0.5) - 1.0


def osc_saw(ph):
    return 2.0 * (ph % 1.0) - 1.0


def osc_sine(ph):
    return np.sin(TWO_PI * ph)


def env_pluck(n, attack=0.004, tau=0.18, release=0.01):
    t = np.arange(n, dtype=np.float64) / SR
    a = np.clip(t / max(attack, 1e-5), 0.0, 1.0)
    e = a * np.exp(-np.maximum(t - attack, 0.0) / tau)
    tail = np.clip((n / SR - t) / max(release, 1e-5), 0.0, 1.0)
    return e * (tail * tail * (3 - 2 * tail))


def env_gate(n, attack=0.005, release=0.02, sustain=1.0):
    t = np.arange(n, dtype=np.float64) / SR
    dur = n / SR
    a = np.clip(t / max(attack, 1e-5), 0.0, 1.0)
    r = np.clip((dur - t) / max(release, 1e-5), 0.0, 1.0)
    return a * (r * r * (3 - 2 * r))


def env_swell(n, attack, release):
    t = np.arange(n, dtype=np.float64) / SR
    dur = n / SR
    a = np.clip(t / max(attack, 1e-5), 0.0, 1.0)
    r = np.clip((dur - t) / max(release, 1e-5), 0.0, 1.0)
    a = np.sin(0.5 * np.pi * a) ** 2
    r = np.sin(0.5 * np.pi * r) ** 2
    return a * r


def bitcrush(x, bits=7):
    levels = float(2 ** (bits - 1))
    return np.round(np.clip(x, -1.0, 1.0) * levels) / levels


# --------------------------------------------------------------------------
# Filters (FIR for isolated notes, zero-phase circular FFT filters for loops)
# --------------------------------------------------------------------------
def fir_lowpass(x, cutoff, taps=47):
    fc = min(cutoff, SR * 0.45) / SR
    k = np.arange(taps) - (taps - 1) / 2.0
    h = 2.0 * fc * np.sinc(2.0 * fc * k) * np.hanning(taps)
    h /= h.sum()
    return np.convolve(x, h, mode="same")


def fir_highpass(x, cutoff, taps=47):
    return x - fir_lowpass(x, cutoff, taps)


def circ_filter(st, gain_fn, n):
    """Zero-phase circular filter on (N,) or (N,2) via FFT; gain_fn(freqs)->gain."""
    f = np.fft.rfftfreq(n, 1.0 / SR)
    H = gain_fn(f)
    X = np.fft.rfft(st, axis=0)
    if st.ndim == 2:
        H = H[:, None]
    return np.fft.irfft(X * H, n=n, axis=0)


def lp_gain(cutoff, order=2):
    def g(f):
        return 1.0 / np.sqrt(1.0 + (f / cutoff) ** (2.0 * order))
    return g


def hp_gain(cutoff, order=2):
    def g(f):
        ff = np.maximum(f, 1e-6)
        return 1.0 / np.sqrt(1.0 + (cutoff / ff) ** (2.0 * order))
    return g


def bp_gain(lo, hi, order=2):
    g1 = hp_gain(lo, order)
    g2 = lp_gain(hi, order)
    return lambda f: g1(f) * g2(f)


def circ_lowpass(st, cutoff, order=2):
    n = len(st)
    return circ_filter(st, lp_gain(cutoff, order), n)


def circ_highpass(st, cutoff, order=2):
    n = len(st)
    return circ_filter(st, hp_gain(cutoff, order), n)


# --------------------------------------------------------------------------
# Circular (seamless) buffer ops
# --------------------------------------------------------------------------
def add_wrap(buf, start, sig, pan=0.0, gain=1.0):
    """Add mono `sig` into stereo circular buffer `buf` at sample `start`."""
    N = len(buf)
    ang = (pan + 1.0) * 0.25 * math.pi
    gl = math.cos(ang) * gain
    gr = math.sin(ang) * gain
    start = int(start) % N
    n = len(sig)
    for ch, g in ((0, gl), (1, gr)):
        if g == 0.0:
            continue
        x = sig * g
        if start + n <= N:
            buf[start:start + n, ch] += x
        else:
            k = N - start
            buf[start:, ch] += x[:k]
            rem = x[k:]
            while len(rem) > 0:
                m = min(N, len(rem))
                buf[:m, ch] += rem[:m]
                rem = rem[m:]


def ping_pong_echo(buf, delay_samples, fb=0.35, taps=3, wet=0.4, cross=True):
    N = len(buf)
    out = buf.copy()
    src = buf.copy()
    for _ in range(taps):
        src = np.roll(src, int(delay_samples), axis=0) * fb
        out += (src[:, ::-1] if cross else src) * wet
    return out


def make_reverb_ir(seconds, seed, lo=220.0, hi=3800.0):
    n = int(seconds * SR)
    rng = np.random.default_rng(seed)
    noise = rng.standard_normal((n, 2))
    t = np.arange(n) / SR
    env = np.exp(-t * (6.9 / seconds))
    k = int(0.018 * SR)
    env[:k] *= np.linspace(0.0, 1.0, k) ** 2
    ir = noise * env[:, None]
    f = np.fft.rfftfreq(n, 1.0 / SR)
    H = bp_gain(lo, hi, 2)(f)[:, None]
    ir = np.fft.irfft(np.fft.rfft(ir, axis=0) * H, n=n, axis=0)
    ir /= np.sqrt((ir ** 2).sum(axis=0, keepdims=True))
    return ir


def circ_convolve(st, ir):
    """Circular convolution of stereo loop with stereo IR (seamless reverb)."""
    N = len(st)
    if len(ir) != N:
        ir_p = np.zeros((N, ir.shape[1]) if ir.ndim == 2 else N)
        m = min(N, len(ir))
        ir_p[:m] = ir[:m]
        ir = ir_p
    return np.fft.irfft(np.fft.rfft(st, axis=0) * np.fft.rfft(ir, axis=0), n=N, axis=0)


def periodic_noise(N, seed, gain_fn, slope=0.5):
    rng = np.random.default_rng(seed)
    white = rng.standard_normal((N, 2))
    f = np.fft.rfftfreq(N, 1.0 / SR)
    H = gain_fn(f) / np.maximum(f, 35.0) ** slope
    H[0] = 0.0
    y = np.fft.irfft(np.fft.rfft(white, axis=0) * H[:, None], n=N, axis=0)
    return y / np.sqrt((y ** 2).mean())


def set_rms(st, target):
    return st * (target / max(rms(st), 1e-12))


def scale_abspeak(st, target):
    return st * (target / max(float(np.abs(st).max()), 1e-12))


def master_loop(mix, rms_db, peak_target=0.80, ceiling=0.86, iters=8):
    """Centre, set loudness, and gently soft-limit peaks into [0.75, 0.85]."""
    y = mix - mix.mean(axis=0, keepdims=True)
    target = db_to_lin(rms_db)
    y = y * (target / rms(y))
    for _ in range(iters):
        pk = float(np.abs(y).max())
        if pk <= ceiling:
            break
        # soft-knee tanh limiter only above 60% of the ceiling
        knee = ceiling * 0.6
        a = np.abs(y)
        over = a > knee
        y = np.where(over, np.sign(y) * (knee + (ceiling - knee) * np.tanh((a - knee) / (ceiling - knee))), y)
        y = y * (target / rms(y))
    pk = float(np.abs(y).max())
    if pk > ceiling:  # hard guarantee
        y = np.tanh(y / ceiling * 1.02) / np.tanh(1.02) * ceiling
        y = y * (target / rms(y))
        pk = float(np.abs(y).max())
    return y, pk


# ==========================================================================
# LOOP 1 -- ambient_singularity.wav
# Cozy pixel-space chiptune: Cmaj7(9) | Am9 | Fmaj7(9) | G6(9), 76 BPM, 12 bars.
# ==========================================================================
def make_ambient_singularity():
    bpm = 76.0
    beat = 60.0 / bpm
    bars = 12
    total_beats = bars * 4
    N = int(round(total_beats * beat * SR))
    spb = N / float(total_beats)            # samples per beat (exact loop fit)

    def pos(b):
        return int(round(b * spb))

    # chord table: arp tones, pad voicing, bass notes
    PROG = [
        dict(arp=[60, 64, 67, 71, 74, 76], pad=[48, 55, 59, 62, 64], root=36, fifth=43, octv=48),  # Cmaj9
        dict(arp=[57, 60, 64, 67, 71, 72], pad=[45, 55, 59, 60, 64], root=33, fifth=40, octv=45),  # Am9
        dict(arp=[53, 60, 64, 67, 69, 72], pad=[53, 57, 60, 64, 67], root=41, fifth=48, octv=53),  # Fmaj9
        dict(arp=[55, 59, 62, 64, 69, 71], pad=[43, 55, 59, 62, 64], root=43, fifth=50, octv=55),  # G6(9)
    ]
    ARP_PAT = [
        [0, 1, 2, 3, 4, 3, 2, 1],
        [0, 1, 2, 3, 4, 5, 4, 2],
        [0, 1, 2, 3, 4, 5, 4, 3],
        [0, 1, 2, 3, 4, 3, 2, 1],
    ]

    # ---------------- pad: warm triangle/sine chord beds, stereo detuned ------
    pad_buf = np.zeros((N, 2))
    for bar in range(bars):
        ch = PROG[bar % 4]
        dur = 4.0 * beat + 0.7
        n = int(dur * SR)
        t = np.arange(n) / SR
        env = env_swell(n, 0.55, 1.05)
        for note in ch["pad"]:
            for det, pan, g in ((-0.0028, -0.58, 0.50), (0.0028, 0.58, 0.50)):
                f = hz(note) * (1.0 + det)
                ph = f * t + 0.137 * note
                x = 0.72 * osc_tri(ph) + 0.28 * osc_sine(ph * 1.0) + 0.10 * osc_sine(ph * 2.0)
                add_wrap(pad_buf, pos(bar * 4), x * env, pan=pan, gain=g * 0.30)
    pad_buf = circ_lowpass(pad_buf, 1450.0, 2)
    pad_buf = circ_highpass(pad_buf, 120.0, 2)
    # slow periodic breathing LFO (integer cycles => seamless)
    tt = np.arange(N) / N
    pad_buf[:, 0] *= 0.86 + 0.14 * np.sin(TWO_PI * 9 * tt)
    pad_buf[:, 1] *= 0.86 + 0.14 * np.sin(TWO_PI * 9 * tt + 0.9)
    pad_buf = set_rms(pad_buf, 0.030)
    dbg('pad', pad_buf)

    # ---------------- bass: soft triangle plucks ---------------------------------
    bass_buf = np.zeros((N, 2))
    bass_pat = [(0.0, 1.45, "root", 1.0), (1.75, 0.30, "root", 0.62),
                (2.5, 0.95, "fifth", 0.85), (3.5, 0.45, "octv", 0.72)]
    for bar in range(bars):
        ch = PROG[bar % 4]
        for (b, d, kind, vel) in bass_pat:
            f = hz(ch[kind])
            n = int(d * beat * SR)
            t = np.arange(n) / SR
            ph = f * t
            x = 0.82 * osc_tri(ph) + 0.18 * fir_lowpass(osc_saw(ph), 420.0)
            env = env_pluck(n, 0.010, 0.85, 0.035)
            add_wrap(bass_buf, pos(bar * 4 + b), x * env, pan=0.0, gain=vel)
    bass_buf = circ_lowpass(bass_buf, 520.0, 2)
    bass_buf = set_rms(bass_buf, 0.046)
    dbg('bass', bass_buf)

    # ---------------- arp: soft 25% pulse eighths + bitcrush + ping-pong echo --
    arp_dry = np.zeros((N, 2))
    for bar in range(bars):
        ch = PROG[bar % 4]
        pat = ARP_PAT[bar % 4]
        for i, idx in enumerate(pat):
            b = bar * 4 + i * 0.5
            f = hz(ch["arp"][idx])
            n = int(0.5 * beat * 0.94 * SR)
            t = np.arange(n) / SR
            ph = f * t + 0.21 * idx
            x = osc_pulse(ph, 0.25)
            env = env_pluck(n, 0.003, 0.155, 0.012)
            vel = 1.0 if i in (0, 4) else (0.86 if i in (2, 6) else 0.72)
            x = bitcrush(x * env, 7)
            x = fir_lowpass(x, 5600.0)
            pan = -0.42 if i % 2 == 0 else 0.42
            add_wrap(arp_dry, pos(b), x, pan=pan, gain=vel)
    arp_buf = ping_pong_echo(arp_dry, 0.75 * spb, fb=0.36, taps=3, wet=0.42, cross=True)
    arp_buf = circ_highpass(arp_buf, 260.0, 2)
    arp_buf = set_rms(arp_buf, 0.064)
    dbg('arp', arp_buf)

    # ---------------- twinkle: sparse high 12.5% pulse sparkles ---------------
    tw_dry = np.zeros((N, 2))
    for bar in range(bars):
        if bar % 4 == 0:
            continue
        ch = PROG[bar % 4]
        for (b_off, tone_idx, vel, pan) in ((1.5, 4, 0.80, 0.55), (3.5, 5, 0.62, -0.55)):
            f = hz(ch["arp"][tone_idx] + 12)
            n = int(0.7 * SR)
            t = np.arange(n) / SR
            ph = f * t + 0.3 * tone_idx
            x = osc_pulse(ph, 0.125) * env_pluck(n, 0.002, 0.26, 0.04)
            x = fir_lowpass(bitcrush(x, 6), 5800.0)
            add_wrap(tw_dry, pos(bar * 4 + b_off), x, pan=pan, gain=vel)
    tw_buf = ping_pong_echo(tw_dry, 0.75 * spb, fb=0.42, taps=3, wet=0.5, cross=True)
    tw_buf = circ_highpass(tw_buf, 600.0, 2)
    tw_buf = set_rms(tw_buf, 0.021)
    dbg('twinkle', tw_buf)

    # ---------------- lead: gentle vibrato triangle/pulse melody (bars 4-11) --
    def lead_note(note, dur_s, vel):
        n = int(dur_s * SR)
        t = np.arange(n) / SR
        ramp = np.clip((t - 0.14) / 0.24, 0.0, 1.0)
        vib = 0.24 * np.sin(TWO_PI * 5.1 * t) * ramp
        f = hz(note) * (2.0 ** (vib / 12.0))
        ph = np.cumsum(f) / SR
        x = 0.78 * osc_tri(ph) + 0.22 * osc_pulse(ph, 0.25)
        env = env_gate(n, 0.030, 0.075)
        return fir_lowpass(x * env, 5600.0) * vel

    lead_rows = [
        # round 2 (bars 4-7)
        (4, [(0, 1.5, 76, 0.92), (1.5, 0.5, 79, 0.80), (2.0, 1.0, 83, 0.95), (3.0, 1.0, 81, 0.86)]),
        (5, [(0, 1.5, 79, 0.92), (1.5, 0.5, 76, 0.80), (2.0, 1.0, 72, 0.84), (3.0, 1.0, 74, 0.86)]),
        (6, [(0, 1.5, 76, 0.92), (1.5, 0.5, 77, 0.80), (2.0, 1.0, 81, 0.95), (3.0, 1.0, 79, 0.86)]),
        (7, [(0, 2.0, 74, 0.92), (2.0, 1.0, 71, 0.82), (3.0, 1.0, 74, 0.86)]),
        # round 3 (bars 8-11)
        (8, [(0, 1.0, 79, 0.90), (1.0, 1.0, 81, 0.86), (2.0, 1.5, 83, 0.96), (3.5, 0.5, 79, 0.80)]),
        (9, [(0, 1.0, 76, 0.90), (1.0, 1.0, 79, 0.86), (2.0, 1.5, 81, 0.95), (3.5, 0.5, 76, 0.80)]),
        (10, [(0, 1.0, 77, 0.90), (1.0, 1.0, 81, 0.88), (2.0, 1.0, 84, 0.98), (3.0, 1.0, 81, 0.88)]),
        (11, [(0, 1.5, 83, 0.95), (1.5, 0.5, 81, 0.82), (2.0, 1.0, 79, 0.88), (3.0, 1.0, 74, 0.84)]),
    ]
    lead_dry = np.zeros((N, 2))
    for (bar, notes) in lead_rows:
        for (b, d, note, vel) in notes:
            x = lead_note(note, d * beat * 0.97 + 0.03, vel)
            add_wrap(lead_dry, pos(bar * 4 + b), x, pan=0.0, gain=0.5)
    lead_buf = ping_pong_echo(lead_dry, 0.75 * spb, fb=0.30, taps=2, wet=0.28, cross=True)
    lead_buf = set_rms(lead_buf, 0.064)
    dbg('lead', lead_buf)

    # ---------------- drums: soft pixel kick & quiet off-beat hats ------------
    def synth_kick(vel=1.0, f0=108.0, f1=44.0, tau=0.12, dur=0.34):
        n = int(dur * SR)
        t = np.arange(n) / SR
        f = f1 + (f0 - f1) * np.exp(-t / 0.032)
        ph = np.cumsum(f) / SR
        body = np.sin(TWO_PI * ph) * np.exp(-t / tau)
        click = 0.18 * np.sin(TWO_PI * 1500.0 * t) * np.exp(-t / 0.004)
        env = np.clip((dur - t) / 0.025, 0.0, 1.0)
        return (body + click) * env * vel

    def synth_hat(vel=1.0, seed=0, tau=0.022, dur=0.075):
        r = np.random.default_rng(seed)
        n = int(dur * SR)
        t = np.arange(n) / SR
        x = r.standard_normal(n)
        x = fir_highpass(x, 5200.0, taps=31)
        x = fir_lowpass(x, 12000.0, taps=31)
        env = (np.exp(-t / tau) * np.clip((dur - t) / 0.008, 0.0, 1.0)
               * np.clip(t / 0.0008, 0.0, 1.0))
        return x * env * vel

    kick_buf = np.zeros((N, 2))
    hat_buf = np.zeros((N, 2))
    for bar in range(bars):
        for (b, vel) in ((0.0, 1.0), (2.0, 0.70)):
            add_wrap(kick_buf, pos(bar * 4 + b), synth_kick(vel), pan=0.0, gain=1.0)
        if bar >= 4:
            add_wrap(kick_buf, pos(bar * 4 + 3.5), synth_kick(0.34, tau=0.08, dur=0.22), pan=0.0, gain=1.0)
        for (b, vel) in ((0.5, 0.50), (1.5, 0.82), (2.5, 0.50), (3.5, 0.82)):
            h = synth_hat(vel, seed=bar * 13 + int(b * 2), tau=0.020 if b in (0.5, 2.5) else 0.028)
            add_wrap(hat_buf, pos(bar * 4 + b), h, pan=0.22 if int(b * 2) % 2 else -0.22, gain=1.0)
    kick_buf = scale_abspeak(kick_buf, 0.30)
    hat_buf = scale_abspeak(hat_buf, 0.085)
    dbg('kick', kick_buf); dbg('hat', hat_buf)

    # ---------------- air pad: periodic filtered noise + slow LFO ------------
    air = periodic_noise(N, 90210, bp_gain(420.0, 2400.0, 2), slope=0.55)
    air[:, 0] *= 0.62 + 0.38 * np.sin(TWO_PI * 11 * tt + 0.4)
    air[:, 1] *= 0.62 + 0.38 * np.sin(TWO_PI * 11 * tt + 2.1)
    air = set_rms(air, 0.014)
    dbg('air', air)

    # ---------------- circular reverb send ------------------------------------
    ir = make_reverb_ir(2.1, 1901, lo=260.0, hi=3600.0)
    send = 0.40 * arp_buf + 0.45 * lead_buf + 0.30 * pad_buf + 0.60 * tw_buf
    wet = circ_convolve(send, ir) * 0.60
    wet = set_rms(wet, 0.024)
    dbg('reverb', wet)

    mix = pad_buf + bass_buf + arp_buf + tw_buf + lead_buf + kick_buf + hat_buf + air + wet
    return master_loop(mix, rms_db=-18.0, peak_target=0.80, ceiling=0.855)


# ==========================================================================
# LOOP 2 -- ambient_nebula.wav
# Darker driving synthwave / harmonic minor: Dm | Bb | Gm | A, 112 BPM, 20 bars.
# ==========================================================================
def make_ambient_nebula():
    bpm = 112.0
    beat = 60.0 / bpm
    bars = 20
    total_beats = bars * 4
    N = int(round(total_beats * beat * SR))     # 1_890_000 samples exactly
    spb = N / float(total_beats)
    step16 = spb / 4.0

    def pos(b):
        return int(round(b * spb))

    def pos16(bar, step):
        return int(round((bar * 4) * spb + step * step16))

    ROOTS = [38, 34, 31, 33]                      # D2, Bb1, G1, A1
    PADS = [
        [50, 57, 62, 65, 69],                     # Dm
        [46, 53, 58, 62, 65],                     # Bb
        [43, 50, 55, 58, 62, 67],                 # Gm
        [45, 52, 57, 61, 64],                     # A (harmonic minor: C#)
    ]

    # ---------------- pad: detuned saw/tri stack, circular lowpass ------------
    pad_buf = np.zeros((N, 2))
    for bar in range(bars):
        chord = PADS[bar % 4]
        dur = 4.0 * beat + 0.45
        n = int(dur * SR)
        t = np.arange(n) / SR
        env = env_swell(n, 0.22, 0.55)
        for note in chord:
            for det, pan, g in ((-0.0042, -0.62, 0.5), (0.0042, 0.62, 0.5)):
                f = hz(note) * (1.0 + det)
                ph = f * t + 0.11 * note
                x = 0.42 * osc_saw(ph) + 0.38 * osc_tri(ph) + 0.20 * osc_sine(ph * 1.0)
                add_wrap(pad_buf, pos(bar * 4), x * env, pan=pan, gain=g * 0.24)
    pad_buf = circ_lowpass(pad_buf, 1500.0, 2)
    pad_buf = circ_highpass(pad_buf, 140.0, 2)
    tt = np.arange(N) / N
    pad_buf[:, 0] *= 0.84 + 0.16 * np.sin(TWO_PI * 21 * tt)
    pad_buf[:, 1] *= 0.84 + 0.16 * np.sin(TWO_PI * 21 * tt + 1.3)
    pad_buf = set_rms(pad_buf, 0.036)
    dbg('pad', pad_buf)

    # ---------------- pulsing 16th-note bass arpeggio -------------------------
    bass_pat = [0, 12, 0, 12, 7, 12, 0, 12, 0, 12, 0, 12, 7, 12, 0, 12]
    bass_dry = np.zeros((N, 2))

    def bass_note(note, dur_s, vel, accent):
        n = int(dur_s * SR)
        t = np.arange(n) / SR
        ph = hz(note) * t
        raw = 0.62 * osc_saw(ph) + 0.38 * osc_pulse(ph, 0.5)
        env = env_pluck(n, 0.0025, 0.085, 0.010)
        x = raw * env
        bright = fir_lowpass(x, 1500.0 if accent else 1100.0)
        dark = fir_lowpass(x, 420.0)
        y = 0.62 * dark + 0.38 * bright + 0.22 * x
        return bitcrush(y, 7) * vel

    for bar in range(bars):
        root = ROOTS[bar % 4]
        for s in range(16):
            off = bass_pat[s]
            acc = (s % 4 == 0)
            vel = 1.0 if acc else (0.86 if s % 2 == 0 else 0.70)
            x = bass_note(root + off, step16 * 0.90 / SR, vel, acc)
            add_wrap(bass_dry, pos16(bar, s), x, pan=0.06 * (1 if s % 2 else -1), gain=1.0)
    bass_buf = circ_lowpass(bass_dry, 1900.0, 2)
    bass_buf = circ_highpass(bass_buf, 38.0, 2)
    bass_buf = np.tanh(bass_buf * 2.6) / 1.0
    bass_buf = circ_lowpass(bass_buf, 2400.0, 1)
    bass_buf = set_rms(bass_buf, 0.056)
    dbg('bass', bass_buf)

    # ---------------- square/saw lead with ping-pong dotted-8th echo ----------
    def lead_note(note, dur_s, vel):
        n = int(dur_s * SR)
        t = np.arange(n) / SR
        ramp = np.clip((t - 0.10) / 0.18, 0.0, 1.0)
        vib = 0.16 * np.sin(TWO_PI * 5.7 * t) * ramp
        f = hz(note) * (2.0 ** (vib / 12.0))
        ph = np.cumsum(f) / SR
        x = 0.62 * osc_pulse(ph, 0.5) + 0.26 * osc_pulse(ph + 0.043, 0.25) + 0.18 * osc_saw(ph)
        env = env_gate(n, 0.006, 0.045)
        x = fir_lowpass(x * env, 6200.0, taps=41)
        return bitcrush(x * 0.9, 7) * vel

    motif_a = [
        [(0, 1.5, 74), (1.5, 0.5, 77), (2.0, 0.5, 81), (2.5, 0.5, 79), (3.0, 1.0, 77)],   # Dm
        [(0, 1.5, 74), (1.5, 0.5, 77), (2.0, 1.0, 70), (3.0, 1.0, 74)],                     # Bb
        [(0, 1.0, 79), (1.0, 0.5, 82), (1.5, 0.5, 81), (2.0, 1.0, 79), (3.0, 1.0, 77)],    # Gm
        [(0, 1.5, 76), (1.5, 0.5, 73), (2.0, 1.0, 76), (3.0, 1.0, 81)],                     # A
    ]
    motif_a2_last = [(0, 1.5, 76), (1.5, 0.5, 73), (2.0, 1.0, 76), (3.0, 1.0, 73)]
    motif_b = [
        [(0, 0.5, 81), (0.5, 0.5, 79), (1.0, 0.5, 77), (1.5, 0.5, 76), (2.0, 1.0, 74), (3.0, 1.0, 77)],
        [(0, 1.0, 74), (1.0, 0.5, 77), (1.5, 0.5, 79), (2.0, 1.0, 82), (3.0, 1.0, 81)],
        [(0, 1.0, 79), (1.0, 0.5, 77), (1.5, 0.5, 76), (2.0, 1.0, 74), (3.0, 1.0, 70)],
        [(0, 1.5, 73), (1.5, 0.5, 76), (2.0, 1.0, 81), (3.0, 0.5, 79), (3.5, 0.5, 76)],
    ]
    lead_chart = {}
    # round 2 (bars 4-7): motif A ; round 3 (bars 8-11): motif A with varied last bar
    for i, notes in enumerate(motif_a[:3]):
        lead_chart[4 + i] = notes
    lead_chart[7] = motif_a[3]
    for i, notes in enumerate(motif_a[:3]):
        lead_chart[8 + i] = notes
    lead_chart[11] = motif_a2_last
    # round 4 (bars 12-15): motif B ; round 5 (bars 16-19): motif A -> lift
    for i, notes in enumerate(motif_b):
        lead_chart[12 + i] = notes
    for i, notes in enumerate(motif_a[:3]):
        lead_chart[16 + i] = notes
    lead_chart[19] = [(0, 1.5, 76), (1.5, 0.5, 73), (2.0, 1.0, 76), (3.0, 0.5, 81), (3.5, 0.5, 73)]

    lead_dry = np.zeros((N, 2))
    for bar, notes in lead_chart.items():
        for k, (b, d, note) in enumerate(notes):
            vel = 0.96 if k == 0 and b == 0 else (0.9 if d >= 1.0 else 0.8)
            x = lead_note(note, d * beat * 0.95, vel)
            add_wrap(lead_dry, pos(bar * 4 + b), x, pan=0.0, gain=0.5)
    lead_buf = ping_pong_echo(lead_dry, 0.75 * spb, fb=0.40, taps=3, wet=0.40, cross=True)
    lead_buf = circ_highpass(lead_buf, 220.0, 2)
    lead_buf = set_rms(lead_buf, 0.070)
    dbg('lead', lead_buf)

    # ---------------- drums: heartbeat kick, gated snare, hats ---------------
    def synth_kick(vel=1.0, f0=112.0, f1=42.0, tau=0.13, dur=0.36):
        n = int(dur * SR)
        t = np.arange(n) / SR
        f = f1 + (f0 - f1) * np.exp(-t / 0.030)
        ph = np.cumsum(f) / SR
        body = np.sin(TWO_PI * ph) * np.exp(-t / tau)
        body += 0.35 * np.sin(TWO_PI * 2.0 * ph) * np.exp(-t / 0.035)
        click = 0.22 * np.sin(TWO_PI * 1800.0 * t) * np.exp(-t / 0.0035)
        env = np.clip((dur - t) / 0.02, 0.0, 1.0)
        return (body + click) * env * vel

    def synth_snare(seed, gate=0.115, vel=1.0):
        r = np.random.default_rng(seed)
        n = int((gate + 0.006) * SR)
        t = np.arange(n) / SR
        noise = r.standard_normal(n)
        # brighten noise: simple 2-tap highpass then bandlimit
        noise = fir_highpass(noise, 900.0, taps=31)
        noise = fir_lowpass(noise, 7000.0, taps=31)
        body = np.sin(TWO_PI * (185.0 * t + 40.0 * np.exp(-t / 0.03) * 0.01))
        env = np.minimum(t / 0.002, 1.0) * (0.25 + 0.75 * np.exp(-t / 0.055))
        x = (0.80 * noise + 0.45 * body) * env
        x = bitcrush(x, 6)
        # hard gate with short fade-out (gated drum)
        k = int(0.012 * SR)
        x[-k:] *= np.linspace(1.0, 0.0, k)
        return x * vel

    def synth_hat(vel=1.0, seed=0, tau=0.020, dur=0.06):
        r = np.random.default_rng(seed)
        n = int(dur * SR)
        t = np.arange(n) / SR
        x = r.standard_normal(n)
        x = fir_highpass(x, 6000.0, taps=31)
        x = fir_lowpass(x, 12500.0, taps=31)
        env = (np.exp(-t / tau) * np.clip((dur - t) / 0.006, 0.0, 1.0)
               * np.clip(t / 0.0008, 0.0, 1.0))
        return x * env * vel

    kick_buf = np.zeros((N, 2))
    snare_buf = np.zeros((N, 2))
    hat_buf = np.zeros((N, 2))
    for bar in range(bars):
        rnd = bar // 4   # 0..4
        # heartbeat kick: lub-dub on beats 1 and 3
        for (b, v1, v2) in ((0.0, 1.0, 0.52), (2.0, 0.90, 0.46)):
            add_wrap(kick_buf, pos(bar * 4 + b), synth_kick(v1, tau=0.15), pan=0.0, gain=1.0)
            add_wrap(kick_buf, pos(bar * 4 + b + 0.40), synth_kick(v2, f0=95.0, f1=40.0, tau=0.095, dur=0.24),
                     pan=0.0, gain=1.0)
        if rnd >= 1:
            for (b, vel, pan) in ((1.0, 1.0, -0.08), (3.0, 0.95, 0.08)):
                add_wrap(snare_buf, pos(bar * 4 + b), synth_snare(bar * 5 + int(b), gate=0.115, vel=vel),
                         pan=pan, gain=1.0)
        if rnd >= 1 or bar >= 2:
            # 16th hats (quiet), accented on the off-beat 8ths
            for s in range(16):
                if s % 4 == 0:
                    continue
                vel = 0.85 if s % 4 == 2 else 0.48
                add_wrap(hat_buf, pos16(bar, s), synth_hat(vel, seed=bar * 31 + s, tau=0.016 if s % 2 else 0.024),
                         pan=0.25 if s % 2 else -0.25, gain=1.0)
    kick_buf = scale_abspeak(kick_buf, 0.32)
    snare_buf = scale_abspeak(snare_buf, 0.20)
    hat_buf = scale_abspeak(hat_buf, 0.10)
    dbg('kick', kick_buf); dbg('snare', snare_buf); dbg('hat', hat_buf)

    # ---------------- atmosphere: periodic band noise + sub drone -------------
    air = periodic_noise(N, 55123, bp_gain(350.0, 2600.0, 2), slope=0.6)
    air[:, 0] *= 0.60 + 0.40 * np.sin(TWO_PI * 17 * tt + 0.3)
    air[:, 1] *= 0.60 + 0.40 * np.sin(TWO_PI * 17 * tt + 2.4)
    air = set_rms(air, 0.015)
    dbg('air', air)

    # ---------------- circular reverb send ------------------------------------
    ir = make_reverb_ir(1.9, 2902, lo=300.0, hi=4200.0)
    send = 0.40 * lead_buf + 0.30 * pad_buf + 0.45 * snare_buf
    wet = circ_convolve(send, ir) * 0.55
    wet = set_rms(wet, 0.022)
    dbg('reverb', wet)

    mix = (pad_buf + bass_buf + lead_buf + kick_buf + snare_buf + hat_buf + air + wet)
    return master_loop(mix, rms_db=-15.5, peak_target=0.80, ceiling=0.855)


# ==========================================================================
# SFX (mono, 44.1 kHz, 16-bit)
# ==========================================================================
def _finish_sfx(x, peak, fade_out=0.012, fade_in=0.0015):
    x = np.asarray(x, dtype=np.float64).copy()
    x = x - np.mean(x)
    ni = max(1, int(fade_in * SR))
    no = max(1, int(fade_out * SR))
    x[:ni] *= np.sin(0.5 * np.pi * np.linspace(0.0, 1.0, ni)) ** 2
    x[-no:] *= np.sin(0.5 * np.pi * np.linspace(1.0, 0.0, no)) ** 2
    pk = float(np.abs(x).max())
    if pk > 0:
        x = x / pk * peak
    return x


def sfx_click():
    dur = 0.070
    n = int(dur * SR)
    t = np.arange(n) / SR
    f = np.where(t < 0.022, 1245.0, 1661.0)
    ph = np.cumsum(f) / SR
    x = osc_pulse(ph, 0.5) * env_pluck(n, 0.001, 0.028, 0.010)
    x = fir_lowpass(bitcrush(x, 6), 5200.0)
    return _finish_sfx(x, 0.62, 0.010)


def sfx_hover():
    dur = 0.050
    n = int(dur * SR)
    t = np.arange(n) / SR
    x = 0.62 * osc_tri(880.0 * t) + 0.38 * osc_sine(1760.0 * t)
    env = env_pluck(n, 0.002, 0.014, 0.010)
    return _finish_sfx(x * env, 0.30, 0.010)


def sfx_select():
    dur = 0.165
    n = int(dur * SR)
    t = np.arange(n) / SR
    x = np.zeros(n)
    # note 1: E6, note 2: B6
    for (start, d, f, tau, g) in ((0.0, 0.075, 1318.5, 0.040, 0.8), (0.058, 0.107, 1975.5, 0.060, 1.0)):
        n0 = int(start * SR); m = int(d * SR)
        tt = np.arange(m) / SR
        tone = 0.62 * osc_tri(f * tt) + 0.38 * osc_sine(2.0 * f * tt) + 0.18 * osc_sine(f * tt)
        tone *= env_pluck(m, 0.003, tau, 0.012)
        x[n0:n0 + m] += tone * g
    # tiny sparkle
    x += 0.12 * np.sin(TWO_PI * 2637.0 * t) * np.exp(-np.maximum(t - 0.06, 0) / 0.03) * (t > 0.06)
    x = fir_lowpass(bitcrush(x, 8), 7000.0)
    return _finish_sfx(x, 0.68, 0.018)


def sfx_open():
    dur = 0.240
    n = int(dur * SR)
    x = np.zeros(n)
    notes = [(0.000, 523.25), (0.048, 659.25), (0.096, 783.99), (0.144, 1046.5)]
    for i, (start, f) in enumerate(notes):
        n0 = int(start * SR)
        m = n - n0
        t = np.arange(m) / SR
        ph = f * t
        tone = 0.70 * osc_pulse(ph, 0.25) + 0.30 * osc_tri(ph)
        env = env_pluck(m, 0.003, 0.070, 0.020)
        x[n0:] += tone * env * (0.78 + 0.08 * i)
    x = fir_lowpass(bitcrush(x, 7), 5600.0)
    return _finish_sfx(x, 0.70, 0.020)


def sfx_create():
    dur = 0.520
    n = int(dur * SR)
    x = np.zeros(n)
    # coin-style two-note blip then rising sparkle arpeggio
    events = [(0.000, 0.062, 987.77, 0.6, 0.050), (0.056, 0.070, 1318.5, 0.9, 0.070),
              (0.140, 0.085, 1318.5, 0.55, 0.110), (0.195, 0.085, 1568.0, 0.60, 0.120),
              (0.250, 0.085, 1975.5, 0.65, 0.130), (0.305, 0.095, 2637.0, 0.75, 0.150)]
    for (start, d, f, g, tau) in events:
        n0 = int(start * SR); m = int(d * SR)
        t = np.arange(m) / SR
        ph = f * t
        tone = 0.58 * osc_pulse(ph, 0.25) + 0.30 * osc_tri(ph) + 0.20 * osc_sine(2.0 * ph)
        tone *= env_pluck(m, 0.002, tau, 0.012)
        x[n0:n0 + m] += tone * g
    # shimmering sparkle tail
    t = np.arange(n) / SR
    for k, f in enumerate((3136.0, 3951.0, 4186.0, 3520.0)):
        st = 0.34 + 0.04 * k
        m = np.clip(t - st, 0.0, None)
        on = (t >= st)
        x += 0.16 * np.sin(TWO_PI * f * t) * np.exp(-m / 0.055) * on * (0.9 - 0.12 * k)
    x = fir_lowpass(bitcrush(x, 7), 7200.0)
    return _finish_sfx(x, 0.80, 0.06)


def sfx_supernova():
    dur = 2.05
    n = int(dur * SR)
    t = np.arange(n) / SR
    rng = np.random.default_rng(777)
    # 1) explosion noise burst (bitcrushed, darkening)
    noise = rng.standard_normal(n)
    n_lo = fir_lowpass(noise, 1400.0, taps=63)
    n_hi = fir_highpass(noise, 1800.0, taps=63)
    burst = (0.75 * n_lo * np.exp(-t / 0.34) + 0.45 * n_hi * np.exp(-t / 0.11)) * np.clip(t / 0.004, 0, 1)
    burst = bitcrush(burst * 1.4, 6) * 0.60
    # 2) descending boom
    f_boom = 30.0 + 150.0 * np.exp(-t / 0.20)
    ph = np.cumsum(f_boom) / SR
    boom = (np.sin(TWO_PI * ph) + 0.35 * np.sin(TWO_PI * 2.02 * ph) * np.exp(-t / 0.25)) * np.exp(-t / 0.42)
    boom *= np.clip(t / 0.006, 0, 1) * 0.95
    # 3) low growl saw
    f_growl = 38.0 + 70.0 * np.exp(-t / 0.30)
    growl = fir_lowpass(osc_saw(np.cumsum(f_growl) / SR), 520.0, taps=63) * np.exp(-t / 0.38) * 0.5
    growl = bitcrush(growl, 6)
    # 4) sparkle tail
    sparkle = np.zeros(n)
    rng2 = np.random.default_rng(888)
    pings = [1174.7, 1480.0, 1760.0, 2349.3, 2960.0, 3520.0, 3951.1, 4698.6]
    times = np.sort(rng2.uniform(0.42, 1.72, size=16))
    for i, st in enumerate(times):
        f = pings[int(rng2.integers(0, len(pings)))]
        m = int(0.26 * SR)
        tt = np.arange(m) / SR
        amp = (1.0 - (st - 0.42) / 1.45) * 0.22
        ping = (0.6 * np.sin(TWO_PI * f * tt) + 0.4 * osc_pulse(f * tt, 0.25)) * np.exp(-tt / 0.055) * np.clip(tt / 0.002, 0, 1)
        n0 = int(st * SR)
        if n0 + m > n:
            m = n - n0
            ping = ping[:m]
        sparkle[n0:n0 + m] += ping * amp
    sparkle = fir_lowpass(sparkle, 7000.0)
    x = 0.85 * burst + 0.80 * boom + 0.35 * growl + sparkle
    x = np.tanh(x * 1.25) / np.tanh(1.25)
    return _finish_sfx(x, 0.82, 0.16)


def sfx_portal():
    dur = 1.0
    n = int(dur * SR)
    t = np.arange(n) / SR
    # rising pitch sweep with accelerating vibrato
    sweep = 180.0 * (2.0 ** (2.95 * (t / dur) ** 1.15))
    vib = 0.34 * np.sin(TWO_PI * 11.0 * t) * (t / dur)
    f = sweep * (2.0 ** (vib / 12.0))
    ph = np.cumsum(f) / SR
    tone = 0.55 * osc_saw(ph) + 0.45 * osc_pulse(ph, 0.3)
    tone = fir_lowpass(tone, 3800.0, taps=47)
    tone = bitcrush(tone, 7)
    env = np.sin(np.pi * np.clip(t / dur, 0, 1) ** 0.85) ** 1.4
    # swirl: periodic-ish tremolo + noise whoosh
    swirl = 0.62 + 0.38 * np.sin(TWO_PI * (4.0 + 7.0 * t / dur) * t)
    rng = np.random.default_rng(4242)
    noise = rng.standard_normal(n)
    n_band = fir_lowpass(fir_highpass(noise, 500.0, 47), 3200.0, 47)
    n_env = np.sin(np.pi * np.clip(t / dur, 0, 1)) ** 2.2
    x = tone * env * swirl * 0.85 + n_band * n_env * 0.35
    return _finish_sfx(x, 0.72, 0.07)


def sfx_unlock():
    dur = 0.66
    n = int(dur * SR)
    x = np.zeros(n)
    notes = [(0.000, 60, 0.85), (0.070, 64, 0.88), (0.140, 67, 0.92), (0.210, 72, 1.0), (0.305, 76, 0.80)]
    for (start, midi, g) in notes:
        n0 = int(start * SR)
        m = n - n0
        t = np.arange(m) / SR
        f = hz(midi)
        tone = 0.62 * osc_tri(f * t) + 0.28 * osc_sine(f * t) + 0.20 * osc_sine(2.0 * f * t) + 0.10 * osc_pulse(f * t, 0.125)
        env = env_pluck(m, 0.004, 0.17, 0.03)
        x[n0:] += tone * env * g * 0.55
    # soft shimmer
    t = np.arange(n) / SR
    x += 0.05 * np.sin(TWO_PI * 2093.0 * t) * np.exp(-np.maximum(t - 0.22, 0) / 0.16) * (t > 0.22)
    x = fir_lowpass(x, 6500.0)
    return _finish_sfx(x, 0.74, 0.06)


def sfx_deny():
    dur = 0.32
    n = int(dur * SR)
    x = np.zeros(n)
    for (start, d, f, g) in ((0.0, 0.125, 207.65, 0.9), (0.165, 0.140, 174.61, 1.0)):
        n0 = int(start * SR); m = int(d * SR)
        t = np.arange(m) / SR
        ph = f * t
        tone = 0.70 * osc_pulse(ph, 0.5) + 0.30 * osc_saw(ph)
        env = env_gate(m, 0.004, 0.025)
        x[n0:n0 + m] += fir_lowpass(bitcrush(tone * env, 5), 1500.0, taps=47) * g
    return _finish_sfx(x, 0.66, 0.02)


def sfx_whoosh():
    dur = 0.40
    n = int(dur * SR)
    t = np.arange(n) / SR
    rng = np.random.default_rng(31337)
    noise = rng.standard_normal(n)
    bands = [(220.0, 750.0, 0.105, 0.115, 0.9),
             (650.0, 1700.0, 0.185, 0.130, 1.0),
             (1500.0, 4200.0, 0.265, 0.115, 0.8)]
    x = np.zeros(n)
    for (lo, hi, center, width, g) in bands:
        nb = fir_lowpass(fir_highpass(noise, lo, 47), hi, 47)
        env = np.exp(-((t - center) / width) ** 2)
        x += nb * env * g
    # subtle fly-by tone
    f = 190.0 * np.exp(-t / 0.28) + 85.0
    x += 0.16 * np.sin(TWO_PI * np.cumsum(f) / SR) * np.sin(np.pi * np.clip(t / dur, 0, 1)) ** 2
    x = fir_lowpass(bitcrush(x / max(1e-9, np.abs(x).max()) * 0.95, 7), 5200.0)
    return _finish_sfx(x, 0.55, 0.05)


def sfx_pulse():
    dur = 0.145
    n = int(dur * SR)
    t = np.arange(n) / SR
    f = 46.0 + 54.0 * np.exp(-t / 0.030)
    ph = np.cumsum(f) / SR
    x = np.sin(TWO_PI * ph) * np.exp(-t / 0.048)
    x += 0.12 * np.sin(TWO_PI * 240.0 * t) * np.exp(-t / 0.012)
    return _finish_sfx(x, 0.56, 0.02)


def sfx_error():
    dur = 0.245
    n = int(dur * SR)
    x = np.zeros(n)
    for (start, d, f, g) in ((0.0, 0.082, 155.56, 1.0), (0.118, 0.100, 116.54, 1.0)):
        n0 = int(start * SR); m = int(d * SR)
        t = np.arange(m) / SR
        ph = f * t
        tone = 0.62 * osc_pulse(ph, 0.5) + 0.38 * osc_pulse(ph * 1.006, 0.25)
        env = env_pluck(m, 0.003, 0.060, 0.015)
        x[n0:n0 + m] += fir_lowpass(bitcrush(tone * env, 5), 1400.0, taps=47) * g
    return _finish_sfx(x, 0.60, 0.015)


def sfx_save():
    dur = 0.155
    n = int(dur * SR)
    x = np.zeros(n)
    for (start, d, f, g, tau) in ((0.0, 0.060, 1567.98, 0.85, 0.040), (0.048, 0.100, 2093.0, 1.0, 0.060)):
        n0 = int(start * SR); m = int(d * SR)
        t = np.arange(m) / SR
        tone = 0.60 * osc_tri(f * t) + 0.42 * osc_sine(2.0 * f * t)
        env = env_pluck(m, 0.002, tau, 0.010)
        x[n0:n0 + m] += tone * env * g
    x = fir_lowpass(x, 7000.0)
    return _finish_sfx(x, 0.56, 0.015)


SFX = {
    "click": sfx_click,
    "hover": sfx_hover,
    "select": sfx_select,
    "open": sfx_open,
    "create": sfx_create,
    "supernova": sfx_supernova,
    "portal": sfx_portal,
    "unlock": sfx_unlock,
    "deny": sfx_deny,
    "whoosh": sfx_whoosh,
    "pulse": sfx_pulse,
    "error": sfx_error,
    "save": sfx_save,
}


# ==========================================================================
def main():
    os.makedirs(AUDIO_DIR, exist_ok=True)

    amb1, pk1 = make_ambient_singularity()
    write_wav(os.path.join(AUDIO_DIR, "ambient_singularity.wav"), amb1, stereo=True)
    print(f"ambient_singularity.wav: {len(amb1) / SR:.3f}s  RMS {20 * math.log10(rms(amb1)):.2f} dBFS  peak {pk1:.3f}")

    amb2, pk2 = make_ambient_nebula()
    write_wav(os.path.join(AUDIO_DIR, "ambient_nebula.wav"), amb2, stereo=True)
    print(f"ambient_nebula.wav:      {len(amb2) / SR:.3f}s  RMS {20 * math.log10(rms(amb2)):.2f} dBFS  peak {pk2:.3f}")

    for name, fn in SFX.items():
        x = fn()
        write_wav(os.path.join(AUDIO_DIR, f"{name}.wav"), x, stereo=False)
        print(f"{name + '.wav':<18} {len(x) / SR:.3f}s  peak {np.abs(x).max():.3f}  RMS {20 * math.log10(max(rms(x), 1e-12)):.2f} dBFS")

    print("Audio written to", AUDIO_DIR)


if __name__ == "__main__":
    main()
