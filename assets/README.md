# QUAZAR Pixel Edition — assets

Everything in `assets/sprites/`, `assets/icons/` and `assets/audio/` is **original, procedurally
generated** pixel art / chiptune audio, produced by the Python scripts in `scripts/` from code,
palette ramps and hand-authored pixel matrices. No external or copyrighted art, sprites, icons,
samples or loops were used. The concept art
(`~/Downloads/7317B7C0-B0DD-4DF6-9E8D-C4E2621B4103.png`) was used only as a visual reference for
palette, mood and composition.

Fonts in `assets/fonts/` are third-party SIL Open Font License 1.1 files (see [Fonts](#fonts)).

| Folder | Contents | Size |
|---|---|---|
| `assets/sprites/` | 13 PNG sprites (hero black hole, planets, comet, asteroids, nebulae, sparkle, logo, cursor) | 88 KB |
| `assets/icons/` | 43 UI glyph icons (16×16 PNG) + 3 application icons (`quazar-512/256/128.png`) | 200 KB |
| `assets/audio/` | 2 seamless stereo music loops + 13 mono SFX (WAV, 44.1 kHz, 16-bit PCM) | 14.9 MB |
| `assets/fonts/` | JetBrainsMono Nerd Font Mono (Regular/Bold) + OFL text (used by the 1-bit pixel text renderer) | 5.0 MB |

74 generated asset files, 14,854,859 bytes total, all verified by
`python3 scripts/verify_pixel_assets.py` (**606 checks, 0 failures**).

---

## Palette

Taken from the concept art. Pixel art uses flat palette entries with 4×4 Bayer ordered dithering
between ramp steps, 1 px dark outlines (`#0a0714`) and **no antialiasing or blur**.

| Role | Hex | Notes |
|---|---|---|
| Space / near-black indigo | `#080611` `#0c0a1c` `#0d0a1c` `#14102a` | backgrounds, dark accents |
| Panel fill | `#120e24` `#1b1533` `#1a1533` | UI panels, icon tiles |
| Deep purple / violet | `#2a1a4e` `#3a2466` `#52328a` `#6b3fa0` | swirl halo, borders, deep fills |
| Bright violet | `#8a55c8` `#b06cf0` `#c55ad8` | halos, highlights, violet icons |
| Magenta / pink | `#e07bd8` `#f09ae0` `#ffb6ec` | accents, pink icons, nebula B |
| Warm orange / rust | `#a8321a` `#c9451c` `#e65a20` `#ff7a26` `#ff8a2a` | accretion disk, orange fills |
| Amber / gold | `#ffa23a` `#ffb347` `#ffc35a` | photon ring, gold fills, stars |
| Pale gold / warm white | `#ffe6a8` `#fff3d6` `#fffaf0` | hottest disk core, highlights |
| Accretion shadow | `#030208` `#05030d` `#070513` `#0b081a` `#110d26` | event-horizon core |
| Pale text / cream | `#f4e9dc` `#fffaf2` | paper, text, highlights |
| Light / muted lavender | `#d6c8f5` `#a99cc4` `#9a86c8` `#6e6390` | icon fills, secondary text |
| Cyan / blue (icy assets) | `#8fdcf5` `#6fd8f5` `#3a7fc4` `#2f8fd0` | comet, ice planet, eye/search lens |
| Line / outline | `#0a0714` | every sprite/icon 1 px outline |

Full ramps live at the top of `scripts/generate_pixel_assets.py` (`BH_RAMP`, `VIOLET_RAMP`,
`SHADOW_RAMP`, `OCEAN_RAMP`, `LAND_RAMP`, `ICE_RAMP`, `CLOUD_RAMP`, asteroid/nebula ramps).

---

## Sprites — `assets/sprites/` (PNG, RGBA, exact pixel size)

| File | Size | Visible px | Alpha | Description |
|---|---|---|---|---|
| `blackhole.png` | 144×96 | 4354 | 0/150–255 | **Hero Gargantua.** Deep near-black shadow (`r = 19.5 px`), hot white/gold photon ring, tilted (9°) orange→amber→pale-yellow accretion disk with dark rust rim, bright "inner fire" streak crossing in front of the shadow, lensed gold arch hugging the shadow top, and wispy violet/purple/magenta swirl bands with dithered falloff. Transparent outside the glow/render; halo fades out before the canvas edge. |
| `planet_terran.png` | 32×32 | 680 | opaque | Ocean world: deep→teal oceans, green/ochre continents with wobbling coastlines and shallow shelves, polar ice, swirling white cloud systems, ocean glint, terminator shadow, 1 px dark outline. Lit from upper-left. |
| `planet_ringed.png` | 40×32 | 575 | opaque | Warm gas giant (orange/amber/cream bands, dark equator belt, small specular glint, night-side maroon limb) with a pale tilted ring (gold/cream main band, faint lavender inner band, dark separation outline) spanning the full width, back half dimmed behind the planet, front half crossing in front; tiny moon at top-right. |
| `planet_ice.png` | 28×28 | 500 | opaque | Icy cyan/violet world with wavy frost bands, violet frost patches, four elliptical craters (dark bowl, lit lower-right rim, shaded upper-left rim), polar frost cap, glint, night side. |
| `comet.png` | 26×12 | 115 | opaque | Icy cyan/white comet head on the left (dark outline) with a broken, tapering pixel tail of cyan→blue→violet streaks to the right and a few stray sparkle pixels. |
| `asteroid_a.png` | 12×12 | 104 | opaque | Hand-drawn rocky grey-purple asteroid, top-left highlight, one crater, 1 px dark outline. |
| `asteroid_b.png` | 16×16 | 162 | opaque | Larger rounder asteroid with crater (dark bowl + bright lower-right rim), dither-free ramp shading. |
| `asteroid_c.png` | 20×18 | 271 | opaque | Largest asteroid with two craters, stronger top-left highlight and bottom-right falloff. |
| `nebula_a.png` | 256×144 | 21179 | 0–238 | Semi-transparent indigo→blue-violet→purple→pink cloud field (domain-warped FBM + soft filaments), ordered-dithered alpha tiers (36 px steps) and colour ramp, sparse 1 px stardust accents. **Alpha is exactly 0 on every border pixel**; fully fades toward all edges/corners. Use as parallax decor (blend normally, e.g. 70–100% opacity). |
| `nebula_b.png` | 256×144 | 23604 | 0–238 | Warmer magenta/pink/purple variant with peach-gold accents in the densest cores; same construction and border guarantees. |
| `sparkle.png` | 11×11 | 29 | 0/255 | 4-point pixel star: warm gold vertical arms, pink/violet horizontal arms, 5 px white core, 4 diagonal violet glints. |
| `logo.png` | 32×32 | 888 | 0/255 | Small emblem for the HUD: rounded dark-indigo square (radius 6) with violet→pink gradient border, dithered nebula glow, mini black hole (orange ring, dark centre, purple swirl, lensed arch) and gold/lavender sparkle pixels. Corners transparent. |
| `cursor.png` | 12×16 | 108 | 0/255 | Optional pixel arrow cursor: cream fill, lavender shading, gold accent, dark outline; arrow tip is at the top-left. |

Sprite rules: opaque sprites use alpha 0 or 255 only; corners are transparent so outlines and
rounded shapes sit cleanly on panel backgrounds. `blackhole.png` and nebulae use intermediate
alpha only for glow/dither fade (nebula cap 238). All sprites are designed to be drawn at ×2 in the
1280×720+ logical layout (nearest-neighbour).

---

## Icons — `assets/icons/` (16×16 PNG, RGBA)

Each glyph icon is authored as a 14×14 pixel matrix (or procedural pixel geometry), padded by 1 px
and given an automatic 1 px 4-neighbour dark outline (`#0a0714`). Fills use light lavender, peach
gold, violet, pink, cyan and cream on dark-purple fills, limited to ≤ 16 RGBA values per icon.
Logical size is 16×16; draw at ×2 (32×32 screen) with nearest-neighbour filtering.

| Icon | Motif |
|---|---|
| `note` | Cream document with folded gold corner and orange text lines |
| `journal` | Open cream book, lavender spine, violet text lines, pink ribbon bookmark |
| `plan` | Gold scroll with rolled ends and violet text lines |
| `task` | Violet-framed checkbox (dark fill) with a thick gold tick |
| `event` | Calendar (gold header, cream grid) with a gold 5-point sparkle over the lower-right cells |
| `diary` | Pink hardcover book with deep-violet spine, gold heart, pages edge, ribbon + fork |
| `knowledge` | Glowing gold lightbulb with highlight, lavender screw base |
| `list` | Three bullet items: gold bullets + cream lines, violet bullet + lavender line |
| `calendar` | Calendar with two binder rings, gold→orange header, 4×3 grid of violet day cells |
| `search` | Magnifier: lavender ring with white highlight, blue glass with cyan/white glint, gold handle |
| `missions` | Gold/orange pennant flag on a cream pole with base |
| `projects` | Orange/gold planet (lit upper-left, dark lower-right) with a tilted lavender ring |
| `universes` | Portal / galaxy: violet outer ring, pale-gold inner ring, white-hot core, pink accents |
| `settings` | 8-tooth lavender gear with transparent centre hole and light-to-violet shading |
| `tasks` | Clipboard (lavender frame, gold clip) with three ticked rows: gold ✓ + violet line |
| `attachment` | Diagonal paperclip (lavender with white highlight) rasterised from a parametric wire path |
| `clock` | Round clock: lavender bezel, cream face, 2 px deep-violet hands at 3 o'clock, gold centre |
| `lock` | Padlock: lavender shackle, gold body with highlight, orange/rust shading, dark keyhole |
| `save` | Floppy disk: violet body with cut corner, lavender shutter + slot, cream label with lines |
| `edit` | Diagonal pencil: pink eraser, lavender ferrule, gold/orange body, wood tip, violet lead |
| `eye` | Almond eye: cream sclera, cyan iris, dark pupil with white glint |
| `trash` | Trash can: lavender lid, 2 px handle, body with violet ribs, darker base |
| `link` | Two interlocking oval chain links on the diagonal (peach-gold and lavender) |
| `plus` | Chunky gold plus with white highlight edge and orange shade edge |
| `close` | 2 px pink X |
| `minimize` | 2 px lavender horizontal bar |
| `maximize` | Lavender square frame with transparent interior |
| `prev` / `next` | 2 px lavender chevrons (left / right) |
| `back` | 2 px gold left arrow with 45° arrowhead |
| `check` | 2 px gold tick |
| `star` | Gold 4-point star, 4×4 white core, orange tips, diagonal glint pixels |
| `planet` | Small blue/cyan ocean world with green land, white ice cap and glint |
| `folder` | Gold folder with dark-orange tab, cream top highlight edge |
| `import` | Gold arrow pointing down into a lavender tray |
| `export` | Gold arrow pointing up out of a lavender tray |
| `backup` | Archive box: gold lid, lavender body, pink centre strap, darker base |
| `refresh` | Two circular arrows (gold top, lavender bottom) with triangular arrowheads |
| `volume` | Lavender speaker with two gold sound-wave arcs |
| `mute` | Lavender speaker with a 2 px pink X replacing the waves |
| `palette` | Painter's palette: lavender body, pink/gold/cyan/violet paint blobs, transparent thumb hole |
| `help` | Gold question mark with separate dot |
| `info` | Lavender lowercase "i" with serifs and a cyan dot |

All 43 names required by the brief are present:
`note, journal, plan, task, event, diary, knowledge, list, calendar, search, missions, projects,
universes, settings, tasks, attachment, clock, lock, save, edit, eye, trash, link, plus, close,
minimize, maximize, prev, next, back, check, star, planet, folder, import, export, backup,
refresh, volume, mute, palette, help, info`.

### Application icons

| File | Size | Notes |
|---|---|---|
| `quazar-512.png` | 512×512 | 64×64 pixel composition upscaled ×8 (nearest-neighbour, no blur) |
| `quazar-256.png` | 256×256 | same 64×64 grid upscaled ×4 |
| `quazar-128.png` | 128×128 | same 64×64 grid upscaled ×2 |

Composition (64×64 logical): rounded-square dark indigo tile (transparent corners) with a
violet→pink gradient border (light from top-left), dithered deep-space fill, blue/violet nebula
glow, pixel stars, the hero black hole (orange accretion disk, white-gold lensed arch and photon
ring, violet swirl arcs, dark shadow) and four-point gold/lavender sparkles. Because all three
sizes are exact integer nearest-neighbour upscales of one grid, pixel blocks are perfectly crisp
(verified by the verifier).

---

## Audio — `assets/audio/` (WAV, 44.1 kHz, 16-bit PCM, little-endian)

Everything is synthesised by `scripts/generate_pixel_audio.py` with numpy + stdlib `wave`:
naive pulse/triangle/saw/square oscillators, envelopes, bitcrushing, FIR-filtered notes,
zero-phase circular FFT filters, noise-based kick/snare/hats and **circular** delay/reverb.

### Music loops (stereo, seamless)

| File | Duration | Samples | Peak | RMS | Seam jump |
|---|---|---|---|---|---|
| `ambient_singularity.wav` | 37.895 s | 1,671,158 | 0.847 | −18.00 dBFS | 0.020 (p99.9 sample step 0.12) |
| `ambient_nebula.wav` | 42.857 s | 1,890,000 | 0.818 | −15.50 dBFS | 0.014 (p99.9 sample step 0.12) |

**`ambient_singularity.wav`** — cozy warm pixel-space chiptune for night-time (Stardew-Valley-night
mood): **76 BPM, 12 bars (48 beats), C major**, progression `Cmaj7(9) | Am9 | Fmaj7(9) | G6(9)`
× 3 rounds.
* Soft triangle/sine pad (detuned ±0.28 % stereo pairs, circular low-pass 1.45 kHz, slow breathing LFO).
* Triangle bass plucks (root / fifth / octave pattern) through a circular 520 Hz low-pass.
* 25 % pulse arpeggio eighths (7-bit bitcrush, low-passed, alternating pan, dotted-8th ping-pong echo).
* Sparse high 12.5 % pulse "twinkle" off-beats (6-bit bitcrush, long ping-pong echo).
* Gentle vibrato lead melody (triangle + 25 % pulse, 5.1 Hz ±0.24 semitone, delayed onset) in rounds 2–3 (bars 5–12).
* Soft pixel kick (sine pitch drop 108→44 Hz) on beats 1 & 3, ghost kick on 3.5 from bar 5, quiet off-beat hats.
* Airy periodic filtered-noise bed; circular convolution reverb (2.1 s synthetic IR).
* Master: DC removal, RMS set to −18 dBFS, soft-knee tanh limiting to keep peak in 0.75–0.85.

**`ambient_nebula.wav`** — darker, driving synthwave / Dead-Cells-flavoured pixel energy:
**112 BPM, 20 bars (80 beats), D harmonic minor**, progression `Dm | Bb | Gm | A (with C#)`
× 5 rounds with an intro, two lead motifs and variation.
* Pulsing 16th-note bass arpeggio (saw + 50 % pulse, per-note filter envelope, 7-bit bitcrush, tanh saturation, accents on quarters).
* Square/saw lead (50 % + detuned 25 % pulse + saw, 5.7 Hz vibrato, low-pass 6.2 kHz, 7-bit crush) with dotted-8th ping-pong echo; bars 5–20 (intro bars 1–4 have no lead).
* Detuned saw/tri/sine pad, circular low-pass 1.5 kHz, periodic LFO.
* Heartbeat kick ("lub-dub" thumps on beats 1 and 3), gated 6-bit noise snare on beats 2 and 4 (from round 2), 16th hats (from bar 3).
* Atmospheric periodic band-noise bed; circular reverb (1.9 s IR).
* Master: RMS −15.5 dBFS, soft-knee limited, peak ≈ 0.82.

**Why the loops are seamless.** All musical events are added into a loop-length buffer with
wrap-around (`start % N`, tails wrap to the beginning), every echo uses `np.roll` (circular),
reverb/filters are circular FFT convolutions / zero-phase FFT filters whose impulse responses are
zero-padded to exactly the loop length, LFOs complete an integer number of cycles per loop, and the
loop length is an exact rational number of beats (76 BPM × 48 beats; 112 BPM × 80 beats = exactly
1,890,000 samples). Consequently the sample immediately before sample 0 is a true continuation of
the music. Verified numerically: boundary jump and boundary 2nd difference stay well below the
99.9th percentile of ordinary interior sample steps, local RMS around the seam matches global RMS,
DC offset < 1e-4.

### SFX (mono, short chiptune blips)

| File | Duration | Peak | RMS | Character |
|---|---|---|---|---|
| `click.wav` | 0.070 s | 0.620 | −13.0 dBFS | Crisp 50 % square blip, 1245→1661 Hz step, 6-bit crush |
| `hover.wav` | 0.050 s | 0.300 | −22.8 dBFS | Very soft triangle + sine tick at 880/1760 Hz |
| `select.wav` | 0.165 s | 0.680 | −16.2 dBFS | Rising two-note chime E6→B6 (triangle + sine + sparkle) |
| `open.wav` | 0.240 s | 0.700 | −13.1 dBFS | Window-open arpeggio C5–E5–G5–C6, 25 % pulse + triangle |
| `create.wav` | 0.520 s | 0.800 | −13.9 dBFS | Sparkle/coin up-arpeggio with shimmering sine tail |
| `supernova.wav` | 2.050 s | 0.820 | −14.9 dBFS | 6-bit noise burst + descending sine boom + low growl + randomised sparkle pings |
| `portal.wav` | 1.000 s | 0.720 | −18.1 dBFS | Swirling whoosh: rising saw/pulse sweep 180 Hz→~1.4 kHz with accelerating vibrato, tremolo and filtered-noise swell |
| `unlock.wav` | 0.660 s | 0.740 | −16.2 dBFS | Warm major arpeggio C–E–G–C'–E' with soft shimmer |
| `deny.wav` | 0.320 s | 0.660 | −7.8 dBFS | Low two-tone 5-bit buzz 207.7→174.6 Hz (25 ms gap) |
| `whoosh.wav` | 0.400 s | 0.550 | −19.3 dBFS | Camera fly-by: three gaussian-swept noise bands + falling tone |
| `pulse.wav` | 0.145 s | 0.560 | −15.1 dBFS | Soft heartbeat thump (sine 100→46 Hz) |
| `error.wav` | 0.245 s | 0.600 | −12.8 dBFS | Low two-pulse 5-bit error blip 155.6→116.5 Hz |
| `save.wav` | 0.155 s | 0.560 | −17.0 dBFS | Tiny confirm blip G6→C7 (triangle + octave sine) |

All SFX start and end at zero (short cosine-shaped fade-in/out; residual |first|/|last| ≤ 0.003),
are DC-free, peak-normalised to the values above (all ≤ 0.85, no clipping), and are 44.1 kHz
16-bit mono PCM WAV.

---

## Fonts

`assets/fonts/` holds **JetBrainsMono Nerd Font Mono** (the patched Nerd Fonts build of JetBrains
Mono, from the Arch package `ttf-jetbrains-mono-nerd`) and is **not modified** by the asset
generators. It is licensed under the **SIL Open Font License, Version 1.1**; the full licence text
ships next to the fonts as `JetBrainsMonoNerdFont-OFL.txt`.

| File | Family / source | Licence file |
|---|---|---|
| `JetBrainsMonoNerdFontMono-Regular.ttf`, `JetBrainsMonoNerdFontMono-Bold.ttf` | JetBrainsMono Nerd Font Mono — JetBrains Mono (© 2020 The JetBrains Mono Project Authors) patched by Nerd Fonts; system package `ttf-jetbrains-mono-nerd` | `JetBrainsMonoNerdFont-OFL.txt` |

The app uses **only** these two weights for every UI role (headings → Bold, labels/body → Regular,
emphasis → Bold). Text is rasterized by `fontdue` into 1-bit glyphs (coverage thresholded to
strictly on/off pixels) packed into nearest-filtered atlases, giving crisp logical-pixel text on
the 720×450 canvas. Press Start 2P, Silkscreen and Pixelify Sans were used in 0.2.0 and were
replaced by this single family in 0.3.0.

---

## Regeneration & verification

Requirements: **Python 3.10+**, **Pillow** (tested 12.3.0), **numpy** (tested 2.5.5). No other
packages, no network, no fonts or external files needed for generation.

```bash
# regenerate all sprites + icons + app icons   (~2 s)
python3 scripts/generate_pixel_assets.py

# regenerate the 2 music loops + 13 SFX         (~25 s)
python3 scripts/generate_pixel_audio.py

# verify every file: dimensions, palette, alpha rules, icon density,
# WAV format, durations, peak, RMS, seamless-loop metrics, fades
python3 scripts/verify_pixel_assets.py

# everything in one go (generate + generate + verify)
./scripts/build_assets.sh
```

* **Deterministic:** all random streams use fixed seeds (`numpy.random.default_rng(seed)` /
  hand-placed pixel data), and two consecutive full rebuilds produce byte-identical files for all
  74 assets (SHA-256 checked).
* `QUAZAR_AUDIO_DEBUG=1 python3 scripts/generate_pixel_audio.py` additionally prints per-bus RMS,
  peak, spectral centroid and >1 kHz energy for mix balancing.
* `scripts/verify_pixel_assets.py` exits non-zero if any check fails and prints file sizes, key
  metrics and a check summary (sprites 95, icons 366, audio 145 checks).

Generation seeds (for reference): black hole `seed=7`; logo black hole `seed=11`; app-icon black
hole `seed=21`, star placement `seed=4242`; terraformed-planet features are hand-placed;
`nebula_a` `seed=1337`, `nebula_b` `seed=7331`; audio seeds are fixed inside the synth functions
(noise beds 90210 / 55123, reverb IRs 1901 / 2902, etc.).

---

## Iconography & asset usage notes

* **Logical pixel scale:** sprites are authored at 1:1 logical pixels and look best drawn at ×2
  with nearest-neighbour filtering; 16×16 icons therefore appear as 32×32 on screen. The app icons
  are crisp integer upscales (×2/×4/×8) of one 64×64 grid.
* **Transparency:** all PNGs are straight-alpha RGBA. Only `blackhole.png`, `nebula_a.png`,
  `nebula_b.png` use partial alpha for glow / dithered fade; everything else is alpha 0 or 255.
* **Nebulae** are 256×144 parallax decor layers; alpha is guaranteed 0 on the outer 4 px border
  ring (fade window: ~34 px horizontally, ~26 px vertically, elliptical corner fade), so they can
  be tiled/parallax-scrolled without visible seams. `nebula_a` is cool indigo/violet/pink,
  `nebula_b` is warm magenta/pink with gold accents.
* **Audio integration:** both ambient loops are stereo; SFX are mono (duplicate to both channels
  when mixing). Suggested relative gains: music 0.55–0.65, UI clicks 0.6–0.8, supernova 0.9.
  `ambient_singularity.wav` is mastered ~2.5 dB quieter than `ambient_nebula.wav` by design
  (RMS −18 vs −15.5 dBFS).

---

## Provenance / licence

* **Art & audio generated here** (`assets/sprites/*`, `assets/icons/*`, `assets/audio/*`,
  `scripts/generate_pixel_assets.py`, `scripts/generate_pixel_audio.py`,
  `scripts/verify_pixel_assets.py`, `scripts/build_assets.sh`): original work created for QUAZAR
  Pixel Edition; no third-party images, icon packs, sprite sheets, music, samples or sound
  libraries were used or sampled. All shapes come from pixel matrices / math in the generator and
  all sound comes from oscillators, envelopes, filtered noise and synthetic impulse responses.
* **Fonts** in `assets/fonts/`: third-party, SIL OFL 1.1 (see their `*-OFL.txt` files).
* **Concept art**: used as a visual reference for palette, composition and mood only; not
  redistributed here and not embedded in any asset.
