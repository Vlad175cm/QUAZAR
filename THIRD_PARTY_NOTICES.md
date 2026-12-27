# QUAZAR — Third-Party Notices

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
| `adler2` | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 |
| `android_system_properties` | 0.1.7 | MIT OR Apache-2.0 |
| `anstream` | 1.0.1 | MIT OR Apache-2.0 |
| `anstyle` | 1.0.15 | MIT OR Apache-2.0 |
| `anstyle-parse` | 1.0.1 | MIT OR Apache-2.0 |
| `anstyle-query` | 1.1.6 | MIT OR Apache-2.0 |
| `anstyle-wincon` | 3.0.12 | MIT OR Apache-2.0 |
| `arbitrary` | 1.5.0 | MIT OR Apache-2.0 |
| `argon2` | 0.5.3 | MIT OR Apache-2.0 |
| `audir-sles` | 0.1.0 | MIT OR Apache-2.0 |
| `audrey` | 0.3.0 | MIT OR Apache-2.0 |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT |
| `base64ct` | 1.8.3 | Apache-2.0 OR MIT |
| `bitflags` | 1.3.2 | MIT/Apache-2.0 |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 |
| `blake2` | 0.10.6 | MIT OR Apache-2.0 |
| `block-buffer` | 0.10.4 | MIT OR Apache-2.0 |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| `byteorder` | 1.5.1 | Unlicense OR MIT |
| `cc` | 1.16.0 | MIT OR Apache-2.0 |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 |
| `chrono` | 0.4.46 | MIT OR Apache-2.0 |
| `color_quant` | 1.1.0 | MIT |
| `colorchoice` | 1.0.6 | MIT OR Apache-2.0 |
| `core-foundation-sys` | 0.8.7 | MIT OR Apache-2.0 |
| `core_maths` | 0.1.1 | MIT |
| `cpufeatures` | 0.2.17 | MIT OR Apache-2.0 |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 |
| `crypto-common` | 0.1.7 | MIT OR Apache-2.0 |
| `dasp_frame` | 0.11.0 | MIT OR Apache-2.0 |
| `dasp_sample` | 0.11.0 | MIT OR Apache-2.0 |
| `derive_arbitrary` | 1.5.0 | MIT OR Apache-2.0 |
| `digest` | 0.10.7 | MIT OR Apache-2.0 |
| `directories` | 6.0.0 | MIT OR Apache-2.0 |
| `dirs-sys` | 0.5.0 | MIT OR Apache-2.0 |
| `env_filter` | 2.1.0 | MIT OR Apache-2.0 |
| `env_logger` | 0.11.13 | MIT OR Apache-2.0 |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT |
| `errno` | 0.3.15 | MIT OR Apache-2.0 |
| `fallible-iterator` | 0.3.0 | MIT/Apache-2.0 |
| `fallible-streaming-iterator` | 0.1.9 | MIT/Apache-2.0 |
| `fastrand` | 2.5.0 | Apache-2.0 OR MIT |
| `fdeflate` | 0.3.7 | MIT OR Apache-2.0 |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |
| `foldhash` | 0.1.5 | Zlib |
| `fontdue` | 0.9.5 | MIT OR Apache-2.0 OR Zlib |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 |
| `generic-array` | 0.14.7 | MIT |
| `getopts` | 0.2.24 | MIT OR Apache-2.0 |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 |
| `getrandom` | 0.4.4 | MIT OR Apache-2.0 |
| `glam` | 0.27.0 | MIT OR Apache-2.0 |
| `hashbrown` | 0.15.5 | MIT OR Apache-2.0 |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 |
| `hashlink` | 0.10.0 | MIT OR Apache-2.0 |
| `hex` | 0.4.3 | MIT OR Apache-2.0 |
| `hound` | 3.5.1 | Apache-2.0 |
| `iana-time-zone` | 0.1.65 | MIT OR Apache-2.0 |
| `iana-time-zone-haiku` | 0.1.2 | MIT OR Apache-2.0 |
| `image` | 0.24.9 | MIT OR Apache-2.0 |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT |
| `is_terminal_polyfill` | 1.70.2 | MIT OR Apache-2.0 |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |
| `jiff` | 1.1.1 | Unlicense OR MIT |
| `jiff-core` | 1.1.1 | Unlicense OR MIT |
| `jiff-static` | 1.1.1 | Unlicense OR MIT |
| `js-sys` | 0.3.108 | MIT OR Apache-2.0 |
| `lewton` | 0.9.4 | MIT/Apache-2.0 |
| `libc` | 0.2.192 | MIT OR Apache-2.0 |
| `libm` | 0.2.16 | MIT |
| `libredox` | 0.1.25 | MIT |
| `libsqlite3-sys` | 0.35.0 | MIT |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| `log` | 0.4.35 | MIT OR Apache-2.0 |
| `macroquad` | 0.4.16 | MIT OR Apache-2.0 |
| `macroquad_macro` | 0.1.8 | MIT/Apache-2.0 |
| `malloc_buf` | 0.0.6 | MIT |
| `maybe-uninit` | 2.0.0 | Apache-2.0 OR MIT |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `miniquad` | 0.4.11 | MIT OR Apache-2.0 |
| `miniz_oxide` | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| `miniz_oxide` | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| `ndk-sys` | 0.2.2 | MIT OR Apache-2.0 |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 |
| `objc-rs` | 0.2.8 | MIT |
| `ogg` | 0.7.1 | BSD-3-Clause |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 |
| `once_cell_polyfill` | 1.70.2 | MIT OR Apache-2.0 |
| `option-ext` | 0.2.0 | MPL-2.0 |
| `password-hash` | 0.5.0 | MIT OR Apache-2.0 |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT |
| `pkg-config` | 0.3.34 | MIT OR Apache-2.0 |
| `png` | 0.17.16 | MIT OR Apache-2.0 |
| `portable-atomic` | 1.15.0 | Apache-2.0 OR MIT |
| `portable-atomic-util` | 0.2.8 | Apache-2.0 OR MIT |
| `proc-macro2` | 1.0.112 | MIT OR Apache-2.0 |
| `pulldown-cmark` | 0.12.2 | MIT |
| `pulldown-cmark-escape` | 0.11.0 | MIT |
| `quad-alsa-sys` | 0.3.2 | MIT |
| `quad-rand` | 0.2.3 | MIT |
| `quad-snd` | 0.2.8 | MIT/Apache-2.0 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 |
| `r-efi` | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 |
| `redox_users` | 0.5.3 | MIT |
| `regex` | 1.13.2 | MIT OR Apache-2.0 |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 |
| `rusqlite` | 0.37.0 | MIT |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 |
| `same-file` | 1.0.6 | Unlicense/MIT |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `serde_spanned` | 0.6.9 | MIT OR Apache-2.0 |
| `serde_yaml` | 0.9.34+deprecated | MIT OR Apache-2.0 |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 |
| `simd-adler32` | 0.3.10 | MIT |
| `slab` | 0.4.12 | MIT |
| `smallvec` | 0.6.14 | MIT/Apache-2.0 |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 |
| `subtle` | 2.6.1 | BSD-3-Clause |
| `syn` | 2.0.119 | MIT OR Apache-2.0 |
| `syn` | 3.0.10 | MIT OR Apache-2.0 |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 |
| `thiserror-impl` | 2.0.24 | MIT OR Apache-2.0 |
| `tokio` | 1.55.0 | MIT |
| `toml` | 0.8.23 | MIT OR Apache-2.0 |
| `toml_datetime` | 0.6.11 | MIT OR Apache-2.0 |
| `toml_edit` | 0.22.27 | MIT OR Apache-2.0 |
| `toml_write` | 0.1.2 | MIT OR Apache-2.0 |
| `ttf-parser` | 0.25.1 | MIT OR Apache-2.0 |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 |
| `unicase` | 2.10.0 | MIT OR Apache-2.0 |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `unicode-width` | 0.2.3 | MIT OR Apache-2.0 |
| `unsafe-libyaml` | 0.2.11 | MIT |
| `utf8parse` | 0.2.2 | Apache-2.0 OR MIT |
| `uuid` | 1.30.0 | Apache-2.0 OR MIT |
| `vcpkg` | 0.2.15 | MIT/Apache-2.0 |
| `version_check` | 0.9.5 | MIT/Apache-2.0 |
| `walkdir` | 2.5.1 | Unlicense/MIT |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| `wasm-bindgen` | 0.2.131 | MIT OR Apache-2.0 |
| `wasm-bindgen-macro` | 0.2.131 | MIT OR Apache-2.0 |
| `wasm-bindgen-macro-support` | 0.2.131 | MIT OR Apache-2.0 |
| `wasm-bindgen-shared` | 0.2.131 | MIT OR Apache-2.0 |
| `winapi` | 0.3.9 | MIT/Apache-2.0 |
| `winapi-i686-pc-windows-gnu` | 0.4.0 | MIT/Apache-2.0 |
| `winapi-util` | 0.1.11 | Unlicense OR MIT |
| `winapi-x86_64-pc-windows-gnu` | 0.4.0 | MIT/Apache-2.0 |
| `windows-core` | 0.62.2 | MIT OR Apache-2.0 |
| `windows-implement` | 0.60.2 | MIT OR Apache-2.0 |
| `windows-interface` | 0.59.3 | MIT OR Apache-2.0 |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 |
| `windows-result` | 0.4.1 | MIT OR Apache-2.0 |
| `windows-strings` | 0.5.1 | MIT OR Apache-2.0 |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 |
| `winnow` | 0.7.15 | MIT |
| `zip` | 2.6.1 | MIT |
| `zlib-rs` | 0.6.10 | Zlib |
| `zmij` | 1.0.23 | MIT |
| `zopfli` | 0.8.4 | Apache-2.0 |

## Notes

* License strings are reproduced from each crate's Cargo metadata. Some crates
  offer a choice of licenses (e.g. `MIT OR Apache-2.0`); QUAZAR relies on the
  permissive option(s) listed.
* Build-only and target-specific dependencies pulled by Cargo for other
  platforms are included as reported by `cargo metadata`; not every listed
  crate is compiled on Linux x86_64.
* If a license field is empty, the crate did not declare one in its manifest;
  review such crates manually before redistribution.
