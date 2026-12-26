# QUAZAR — offline assets

Everything in `assets/` is original, generated offline by the scripts in
`scripts/` (no external samples, no third-party art, no network). All files are
reproducible from source with fixed seeds.

```
assets/
  models/   6 Sculta sources (.sculta) + glTF binaries (.glb) + iso previews (preview_*.png)
  icons/    quazar-512.png, quazar-256.png, quazar-128.png, quazar.svg
  audio/    2 seamless stereo ambient loops + 10 mono SFX (WAV, 44.1 kHz, 16-bit)
scripts/
  build_models.sh    re-export all models with `sculta eval --strict --scene`
  generate_audio.py  synthesise all ambients + SFX (numpy + stdlib wave)
  render_icon.py     ray-traced black-hole icon renderer (numpy + PIL)
  verify_assets.py   dependency-free verification of every asset (formats, checks, stats)
  build_all.sh       run everything in order
```

---

## 1. 3D models (`assets/models/`)

Each model is a multi-part Sculta scene (`--scene` export). Every part passes
`--strict` with `WT=ok NM=0` and no warnings. Materials are glTF 2.0
metallic–roughness PBR (flat `baseColorFactor`, no textures); emissive parts
additionally use `emissiveFactor` + `KHR_materials_emissive_strength`.
Round parts carry smooth normals (`smooth(...)`), crystals are flat-faceted.

### Coordinate convention (important)

* Sculta sources are **Z-up** (metres, 1 unit = 1 m).
* Sculta's GLB exporter converts to **glTF Y-up**: `(x, y, z)_sculta → (x, z, −y)_gltf`.
  `+X` stays `+X`; Sculta `+Z` becomes glTF `+Y`; Sculta `+Y` becomes glTF `−Z`.
* All tables below give sizes in **Sculta space** (Z-up) and, where relevant,
  the axis in the exported GLB.

| File | Sculta source | GLB | Preview | Parts | Tris | Size |
|---|---|---|---|---|---|---|
| `planet_terran.glb` | `planet_terran.sculta` | 117 KB | `preview_planet_terran.png` | 8 | 6 216 | 2.0 units ⌀ |
| `planet_ringed.glb` | `planet_ringed.sculta` | 295 KB | `preview_planet_ringed.png` | 12 | 7 600 | ~4.2 span |
| `comet.glb` | `comet.sculta` | 65 KB | `preview_comet.png` | 9 | 2 794 | ~2.05 length |
| `beacon.glb` | `beacon.sculta` | 96 KB | `preview_beacon.png` | 6 | 2 100 | 1.2 height |
| `portal_station.glb` | `portal_station.sculta` | 224 KB | `preview_portal_station.png` | 15 | 5 624 | ~4.02 ⌀ × 1.16 |
| `quazar_emblem.glb` | `quazar_emblem.sculta` | 201 KB | `preview_quazar_emblem.png` | 5 | 7 568 | 4.76 ⌀ |

Previews (`preview_*.png`, 640×640) are Sculta studio renders on a white
background — they are only for inspection; the app renders the GLBs itself.

### `planet_terran.glb` — ocean world (project planet)

* **Scale / orientation:** radius **1.0** (diameter 2.0), centred at the origin.
  In Sculta: poles on `±Z`; in the GLB: poles on `±Y` (natural spin axis).
* **Parts:** `ocean`, `land_verdant`, `land_ochre`, `land_jade`, `land_moss`,
  `land_clay`, `ice_n`, `ice_s`.
* **Materials (7):** `ocean_deep` (teal-blue, metal 0.35 / rough 0.28),
  `land_verdant`, `land_ochre`, `land_jade`, `land_moss`, `land_clay`,
  `ice_cap`.
* **Design:** ocean sphere (r = 1.0) + 5 stylized raised continents (flattened
  ellipsoids whose rims sit inside the ocean sphere, so only smooth lenses
  rise ~0.04 above the surface; no booleans) + 2 polar ice caps.
* **Suggested use:** scale to taste; slow spin around local `Y`.

### `planet_ringed.glb` — gas giant (project planet)

* **Scale / orientation:** body radius **1.0**, centred at origin; poles on
  Sculta `±Z` → GLB `±Y`. Ring system lies in the Sculta XY plane, tilted
  **22° around X** (same rotation in GLB). Outer radius ≈ 2.02, total span
  ≈ 4.2 units.
* **Parts (12):** `body`, `band_north_cream`, `band_north_rust`,
  `band_upper_cream`, `band_equator_amber`, `band_south_rust`,
  `band_south_cream`, `band_south_dusk`, `ring_outer`, `ring_inner`,
  `moon_inner`, `moon_outer`.
* **Materials (9):** `gas_giant` (warm brown-amber), `band_cream`,
  `band_rust`, `band_amber`, `band_dusk`, `ring_gold` (pale gold, slight
  emissive 0.25), `ring_ice` (pale cream-blue, emissive 0.25), `moon_ice`,
  `moon_dust`.
* **Design:** seven thin raised cloud bands (tori half-buried in the sphere),
  main ring torus R = 1.55 / tube r = 0.07 flattened to 42 % thickness, inner
  ring R = 1.38 / r = 0.055, one inner shepherd moon (r = 0.075) and one
  outer moon (r = 0.11), both sitting in the tilted ring plane.

### `comet.glb` — event comet

* **Orientation:** nucleus sits near the origin, **tail extends along `+X`**
  in both Sculta and GLB space. Sculta span x = −0.40 … +1.65 (length ≈ 2.05).
* **Scale:** head/coma radius **0.35**, nucleus sphere r = 0.20, tail tip at
  x = +1.65.
* **Parts (9):** `head_core` (white-hot nucleus), `head_coma` (icy cyan),
  `tail_core`, `tail_ion_1..4`, `tail_veil_1..2` (swept-back tapered cone
  streamers).
* **Materials (6):** `comet_nucleus` (emissive 3.2), `comet_coma` (1.8),
  `tail_core` (2.4), `tail_ion` (2.0), `tail_ice` (2.1), `tail_veil` (1.7).
* **Suggested use:** point `+X` away from the orbit motion (i.e. rotate the
  node so the tail trails the comet); add an additive glow sprite if desired.

### `beacon.glb` — constellation / mission marker

* **Orientation / scale:** slim hexagonal bipyramid crystal on the vertical
  axis, **height 1.2** (Sculta z = −0.60 … +0.60 → GLB y = −0.60 … +0.60),
  max crystal radius 0.15, halo ring radius 0.44 (outer width ≈ 0.93).
  Floating: centred on the origin, no base.
* **Parts (6):** `crystal_lower` (cyan half), `crystal_upper` (gold spire),
  `crystal_band` (luminous waist ring), `halo_gold` (thin horizontal halo
  torus, z = 0.05), `halo_cyan` (smaller inner ring tilted 24° around X),
  `shard` (tiny jewel on the gold halo).
* **Materials (6):** `crystal_cyan` (emissive 2.2), `crystal_gold` (2.4),
  `waist_glow` (3.0), `halo_gold` (2.0), `halo_cyan` (2.2), `shard_glow` (3.0).
* **Suggested use:** hover/bob along local `Y`, optional slow spin around `Y`
  (the tilted `halo_cyan` ring then reads as orbital motion).

### `portal_station.glb` — universe portal / relay station emblem

* **Orientation / scale:** portal ring lies in the Sculta XY plane with the
  portal axis on `Z`; in the GLB the ring lies in the `XZ` plane with the
  portal axis on `Y`. Outer ring **R = 1.6, tube r = 0.18** (outer radius
  1.78), orbiting nodes at radius 1.92 (overall radius ≈ 2.01). Central
  crystal is upright on the portal axis, height **1.16** (Sculta z ±0.58).
* **Parts (15):** `ring_outer`, `ring_luminous` (R 1.34, r 0.045, cool blue),
  `ring_ember` (R 1.22, r 0.030), `hub` (R 0.50, r 0.06), four spokes
  `spoke_xp`, `spoke_xn`, `spoke_yp`, `spoke_yn` (Sculta ±X/±Y → GLB ±X/±Z),
  `crystal_lower`, `crystal_upper`, `crystal_band` (cyan waist),
  `node_ne`, `node_nw`, `node_sw`, `node_se` (orbiting relay nodes at 45°).
* **Materials (7):** `ember_gold` (main ring, metallic gold with faint
  emissive), `relay_blue` (emissive 2.6), `ember_glow` (1.8), `hub_bronze`,
  `portal_crystal` (emissive 1.8), `crystal_band_blue` (2.6), `node_blue` (2.4).
* **Suggested use:** spin around local `Y` (portal axis), scale up as a
  universe emblem / decorative marker, pulse node emissive for activity.

### `quazar_emblem.glb` — black-hole emblem (3D source of truth for the icon)

* **Scale / orientation:** black event-horizon sphere **r = 1.0** at origin;
  photon ring torus R = 1.32 / r = 0.035 in the Sculta XY plane (equatorial);
  disk rings `disk_inner` (R 1.74, r 0.055) and `accretion_disk`
  (R 2.02, r 0.13) plus outer `halo_ring` (R 2.36, r 0.022), all flattened
  and **tilted 15° around X**. Outer diameter ≈ 4.76. (The tilt axis is X in
  both spaces; after the Z-up → Y-up conversion the lean mirrors.)
* **Parts (5):** `horizon`, `photon_ring`, `disk_inner`, `accretion_disk`,
  `halo_ring`.
* **Materials (5):** `event_horizon` (near-black, rough 1.0), `photon_ring`
  (warm white-gold, emissive 4.0), `disk_hot` (emissive 3.4), `disk_amber`
  (emissive 2.6), `halo_ember` (emissive 1.8).
* **Note:** the desktop icon itself is rendered by `scripts/render_icon.py`
  with real gravitational lensing (see below), using the same palette and
  geometry proportions as this GLB. The GLB is the 3D/marketing/emblem
  counterpart; the app does not need to load it.

---

## 2. Icons (`assets/icons/`)

| File | Size | Notes |
|---|---|---|
| `quazar-512.png` | 512×512 RGB PNG, ~215 KB | master icon |
| `quazar-256.png` | 256×256 RGB PNG, ~65 KB | downsampled from the float master with Lanczos |
| `quazar-128.png` | 128×128 RGB PNG, ~20 KB | downsampled from the float master with Lanczos |
| `quazar.svg` | 512×512 SVG, ~580 KB | self-contained SVG embedding `quazar-512.png` as base64 (`href` + `xlink:href`), pixel-identical everywhere |

Artwork: Gargantua-like black hole on a deep near-black star field — dark
shadow, thin white-gold photon ring on the shadow edge, warm gold/amber
accretion disk whose far side is gravitationally lensed into the arch above
and the secondary arc below the shadow, turbulent filaments, subtle bloom.
No text. Legible down to 32–48 px.

How it is made (`scripts/render_icon.py`): a numpy ray tracer integrates null
geodesics (`a = −1.5 h² r / r⁵`, velocity-Verlet, r_s = 1) from a camera
18 r_s away at 9.5° elevation, alpha-composites emissive disk crossings
(Doppler beaming + gravitational redshift + turbulent streaks), adds a photon
ring at the critical impact parameter b_c = 3√3/2, samples a procedural
equirectangular star field (4096×2048) along escaped rays, then applies
multi-octave bloom, an anamorphic streak, ACES-style filmic tone mapping,
vignette and dithered Lanczos downsampling. Internal render size 1024×1024,
reduced to 512 / 256 / 128. Deterministic (seed 20261226).

---

## 3. Audio (`assets/audio/`)

Generated by `scripts/generate_audio.py` (numpy + stdlib `wave`, fixed seeds,
~35 s). No external samples. All files 44.1 kHz, 16-bit PCM WAV.

### Ambient loops — stereo, 60.0 s, seamless

Every oscillator frequency / LFO is quantised to an integer number of cycles
per 60 s loop (`k / 60 Hz`), filtered noise is synthesised directly in the
frequency domain at loop length N, and reverb is a circular convolution, so
sample N−1 flows into sample 0 with no discontinuity (verified by comparing
the seam step and second difference against the file's own 99.9th percentile).

| File | Duration | Peak | RMS | Size | Character |
|---|---|---|---|---|---|
| `ambient_gargantua.wav` | 60.00 s | 0.785 | −17.5 dBFS | 10.6 MB | A minor: deep A0/A1 sub drone with slow 0.2 Hz beating, warm evolutive pad chords Am(add9) → Fmaj7 → Dm9 → Em7 (3.75 s crossfades, detuned additive voices), airy solar-wind noise, sparse high glass/bell overtones in A-minor pentatonic, soft 24-per-loop heartbeat pulse (every 2.5 s), 5.2 s circular reverb |
| `ambient_event_horizon.wav` | 60.00 s | 0.795 | −18.0 dBFS | 10.6 MB | D minor, ethereal / weightless: low rumble + D1/D2 drone with beating, choir-like formant pads (`oo`/`oh`/`ah`/`eh` vowels) Dm(add9) → B♭maj7 → Fmaj9 → Asus4(add9), slow breathing air "tides", long attacked glass tones + rare star pings in D-minor pentatonic, 6.2 s circular reverb |

Spectral energy balance: Gargantua ≈ 31 % (<60 Hz) / 32 % (60–250) / 32 %
(250–2 k) / 5 % (>2 k); Event Horizon ≈ 29 / 29 / 35 / 7 %. No clipping; peaks
below 0.85. Both loop exactly for any number of repetitions.

### SFX — mono, 44.1 kHz 16-bit, peak ≤ 0.85, 3–35 ms fade-out (plus short fade-in)

| File | Duration | Peak | RMS dBFS | Description |
|---|---|---|---|---|
| `click.wav` | 0.220 s | 0.78 | −14.2 | soft UI tick: low gravitational thump (128→54 Hz) + tiny airy tick |
| `select.wav` | 0.320 s | 0.76 | −14.6 | gentle two-note chime A5 + E6 with short warm body |
| `open.wav` | 0.720 s | 0.74 | −18.7 | airy whoosh/riser: band noise sweeping 280 Hz → 2.8 kHz + soft rising tone |
| `create.wav` | 0.950 s | 0.82 | −17.5 | bright star "ding": E6/B6 bell chord, upward sparkle run to C8, airy shimmer |
| `supernova.wav` | 2.600 s | 0.84 | −17.0 | deep saturated boom (96→31 Hz) + sub rumble + ignition crack + expanding bright shimmer and high bell cluster |
| `portal.wav` | 1.600 s | 0.82 | −21.1 | swirling whoosh riser (220 Hz → 2.1 kHz with accelerating swirl tremolo) + rising detuned tones + arrival ping |
| `unlock.wav` | 1.150 s | 0.80 | −13.4 | warm rising D-major chord (D3…D5 staggered) with soft shimmer |
| `deny.wav` | 0.380 s | 0.74 | −14.0 | low muted double-thud (two soft 100→60 Hz thumps), deliberately gentle |
| `whoosh.wav` | 0.820 s | 0.76 | −17.0 | camera fly-by air: noise band rising to a pass-by peak then receding |
| `pulse.wav` | 0.200 s | 0.72 | −11.9 | soft heartbeat pulse (66→56 Hz sine thump) for hover/idle accents |

All mono files start and end at digital silence (`|sample| < 0.002`) and have a
clear fade-out over the last 20–350 ms.

---

## 4. Regenerating everything

Prerequisites: `sculta` 0.4.7+ in `PATH`, Python 3 with `numpy` and `PIL`,
bash. No network needed.

```bash
# all at once (models → audio → icon → verification; a few minutes)
bash scripts/build_all.sh

# or individually
bash scripts/build_models.sh                 # sculta re-export + previews, checks WT=ok NM=0
bash scripts/build_models.sh comet beacon    # only selected models

python3 scripts/generate_audio.py            # ~35 s, writes all 12 WAVs + stats table
python3 scripts/generate_audio.py --check    # stats only, no regeneration

python3 scripts/render_icon.py               # ~50 s, 1024² trace -> 512/256/128 PNG + SVG
python3 scripts/render_icon.py --render-size 384 --out /tmp/icon_test   # quick draft

python3 scripts/verify_assets.py             # validates every asset, exits non-zero on failure
```

Single-model Sculta command (what `build_models.sh` runs):

```bash
cd assets/models
sculta eval --strict --scene --out comet.glb --render preview_comet.png --view iso --size 640 comet.sculta
```

`build_models.sh` fails if any part reports `WT!=ok`, `NM!=0`, or if Sculta
prints a warning. `verify_assets.py` re-checks GLB headers (magic `glTF`,
version 2, length, JSON+BIN chunks, expected node names), icon sizes and SVG
embedding, WAV formats, durations, peaks, RMS windows, fade-outs and loop
seams.

## 5. Notes for the app integrator

* Models are compact and untextured; scale them in the scene as needed. No
  animations are baked into the GLBs.
* Emissive strength lives in `KHR_materials_emissive_strength`; renderers that
  ignore that extension still get `emissiveFactor` (the glow colour), so
  `comet`, `beacon`, `portal_station` and `quazar_emblem` remain readable.
* `planet_terran`, `planet_ringed`, `beacon` spin naturally around GLB `+Y`;
  `portal_station` also spins around `+Y`; `comet` travels along `+X` (tail
  trailing). `quazar_emblem`'s disk tilt is around `X`; spin it around the
  tilted disk's normal or leave static.
* Geometry is centred at the origin unless noted (beacon crystal centred;
  comet nucleus near origin, tail to +X; planets centred).
* Ambient loops can be looped sample-accurately without crossfade; if the
  player needs a tiny safety margin, a 20 ms crossfade is inaudible but not
  required. Start app playback at reduced gain (~30–35 % per design).
* No `.desktop` file or other metadata is placed here by design — only icon
  files live in `assets/icons/`.
