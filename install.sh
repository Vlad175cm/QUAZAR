#!/usr/bin/env bash
# QUAZAR installer.
#
# Checks build/runtime dependencies, builds QUAZAR in release mode and installs
# the binary, desktop entry and pixel icons into PREFIX (default: $HOME/.local).
# Works from any directory; safe to re-run (idempotent).
set -euo pipefail

REPO_URL="https://github.com/Vlad175cm/QUAZAR"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
ASSUME_YES=0
SKIP_DEPS=0
DO_UNINSTALL=0

# Minimum supported Rust toolchain (Rust 1.89+: locked dependencies, e.g. uuid 1.30, need >= 1.89).
MIN_RUST_MAJOR=1
MIN_RUST_MINOR=89

# Arch Linux / Arch-based packages covering every dependency checked below.
ARCH_PACKAGES=(base-devel rust pkgconf alsa-lib libx11 libxi libxcursor libxrandr libxinerama mesa)
# Runtime libraries loaded by macroquad (X11 / XWayland + OpenGL).
RUNTIME_LIBS=(libX11.so.6 libXi.so.6 libXcursor.so.1 libXrandr.so.2 libXinerama.so.1 libGL.so.1 libEGL.so.1)

if [[ -t 1 ]]; then
  C_BOLD=$'\033[1m'
  C_GREEN=$'\033[32m'
  C_YELLOW=$'\033[33m'
  C_RED=$'\033[31m'
  C_RESET=$'\033[0m'
else
  C_BOLD=''
  C_GREEN=''
  C_YELLOW=''
  C_RED=''
  C_RESET=''
fi

step() { printf '\n%s[%s]%s %s\n' "$C_BOLD" "$1" "$C_RESET" "$2"; }
ok()   { printf '%s✓%s %s\n' "$C_GREEN" "$C_RESET" "$*"; }
warn() { printf '%s!%s %s\n' "$C_YELLOW" "$C_RESET" "$*" >&2; }
err()  { printf '%serror:%s %s\n' "$C_RED" "$C_RESET" "$*" >&2; }
die()  { err "$*"; exit 1; }

usage() {
  cat <<EOF
QUAZAR installer

Usage: ./install.sh [options]

Checks dependencies, builds QUAZAR in release mode
(cargo build --release --locked) and installs the binary, desktop entry and
512/256/128 PNG icons with "make install".

Options:
  -y, --yes        Install missing packages with pacman without asking (Arch Linux / Arch-based)
      --no-deps    Skip dependency checks and package installation
      --prefix DIR Install into DIR instead of \$HOME/.local (must be writable by your user; default: \${PREFIX:-\$HOME/.local})
      --uninstall  Remove an existing installation from PREFIX (user data is kept)
  -h, --help       Show this help and exit

Environment:
  PREFIX             Installation prefix (default: \$HOME/.local)
  QUAZAR_ALLOW_ROOT  Set to 1 to bypass the "do not run as root" check

Examples:
  ./install.sh
  ./install.sh --yes
  ./install.sh --prefix "\$HOME/apps/quazar"
  ./install.sh --uninstall

Repository: $REPO_URL
EOF
}

normalize_prefix() {
  if [[ -z "$PREFIX" ]]; then
    die "Install prefix must not be empty."
  fi
  if [[ "$PREFIX" == *$'\n'* || "$PREFIX" == *$'\r'* ]]; then
    die "Install prefix must not contain newline or carriage-return characters."
  fi
  if [[ "$PREFIX" == "~" ]]; then
    PREFIX="$HOME"
  elif [[ "$PREFIX" == "~/"* ]]; then
    PREFIX="$HOME/${PREFIX#\~/}"
  fi
  if [[ "$PREFIX" != /* ]]; then
    PREFIX="$PWD/$PREFIX"
  fi
  while [[ "$PREFIX" == */ && "$PREFIX" != "/" ]]; do
    PREFIX="${PREFIX%/}"
  done
}

detect_distro() {
  OS_ID=""
  OS_LIKE=""
  if [[ -r /etc/os-release ]]; then
    # shellcheck disable=SC1091
    OS_ID="$(
      . /etc/os-release 2>/dev/null || true
      printf '%s' "${ID:-}"
    )"
    # shellcheck disable=SC1091
    OS_LIKE="$(
      . /etc/os-release 2>/dev/null || true
      printf '%s' "${ID_LIKE:-}"
    )"
  fi
  IS_ARCH=0
  case " ${OS_ID} ${OS_LIKE} " in
    *" arch "*)
      if command -v pacman >/dev/null 2>&1; then
        IS_ARCH=1
      fi
      ;;
  esac
}

MISSING_ITEMS=()
MISSING_PACKAGES=()
RUST_TOO_OLD=0
CARGO_CURRENT=""
RUST_CURRENT=""

add_missing() {
  # $1 = human-readable item, $2 = Arch Linux package
  MISSING_ITEMS+=("$1")
  local pkg="$2" existing
  if [[ ${#MISSING_PACKAGES[@]} -gt 0 ]]; then
    for existing in "${MISSING_PACKAGES[@]}"; do
      if [[ "$existing" == "$pkg" ]]; then
        return 0
      fi
    done
  fi
  MISSING_PACKAGES+=("$pkg")
}

check_rust_tool() {
  # $1 = command name ("cargo" or "rustc"). Records its version in the
  # matching global and reports missing/failed/too-old toolchains.
  local tool="$1"
  local output="" version="" major="" minor=""

  if ! command -v "$tool" >/dev/null 2>&1; then
    add_missing "$tool (Rust toolchain)" rust
    return 0
  fi

  output="$("$tool" --version 2>/dev/null || true)"
  version="${output#* }"
  version="${version%% *}"
  if [[ "$tool" == "cargo" ]]; then
    CARGO_CURRENT="$version"
  else
    RUST_CURRENT="$version"
  fi

  if [[ -z "$version" ]]; then
    RUST_TOO_OLD=1
    add_missing "$tool >= ${MIN_RUST_MAJOR}.${MIN_RUST_MINOR} ('$tool --version' failed)" rust
    return 0
  fi

  IFS=. read -r major minor _ <<< "$version" || true
  if [[ ! "${major:-}" =~ ^[0-9]+$ || ! "${minor:-}" =~ ^[0-9]+$ ]]; then
    RUST_TOO_OLD=1
    add_missing "$tool >= ${MIN_RUST_MAJOR}.${MIN_RUST_MINOR} (cannot parse version '${version}')" rust
  elif (( major < MIN_RUST_MAJOR || (major == MIN_RUST_MAJOR && minor < MIN_RUST_MINOR) )); then
    RUST_TOO_OLD=1
    add_missing "$tool >= ${MIN_RUST_MAJOR}.${MIN_RUST_MINOR} (found ${version})" rust
  fi
}

check_dependencies() {
  MISSING_ITEMS=()
  MISSING_PACKAGES=()
  RUST_TOO_OLD=0
  CARGO_CURRENT=""
  RUST_CURRENT=""

  check_rust_tool cargo
  check_rust_tool rustc

  if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1; then
    add_missing "C compiler (cc/gcc)" base-devel
  fi
  if ! command -v make >/dev/null 2>&1; then
    add_missing "make" base-devel
  fi

  if ! command -v pkg-config >/dev/null 2>&1; then
    add_missing "pkg-config (pkgconf)" pkgconf
    add_missing "ALSA development files (alsa-lib; pkg-config is not available to check alsa.pc)" alsa-lib
  elif ! pkg-config --exists alsa >/dev/null 2>&1; then
    add_missing "ALSA development files (alsa-lib, pkg-config 'alsa')" alsa-lib
  fi

  local ldconfig_bin="" cache="" lib=""
  if command -v ldconfig >/dev/null 2>&1; then
    ldconfig_bin="$(command -v ldconfig)"
  elif [[ -x /sbin/ldconfig ]]; then
    ldconfig_bin="/sbin/ldconfig"
  fi
  if [[ -n "$ldconfig_bin" ]]; then
    cache="$("$ldconfig_bin" -p 2>/dev/null || true)"
    for lib in "${RUNTIME_LIBS[@]}"; do
      if ! grep -qE "(^|[[:space:]])${lib//./\\.}([[:space:]]|$)" <<< "$cache"; then
        case "$lib" in
          libX11.so.6)            add_missing "libX11.so.6 (libx11)" libx11 ;;
          libXi.so.6)             add_missing "libXi.so.6 (libxi)" libxi ;;
          libXcursor.so.1)        add_missing "libXcursor.so.1 (libxcursor)" libxcursor ;;
          libXrandr.so.2)         add_missing "libXrandr.so.2 (libxrandr)" libxrandr ;;
          libXinerama.so.1)       add_missing "libXinerama.so.1 (libxinerama)" libxinerama ;;
          libGL.so.1|libEGL.so.1) add_missing "${lib} (mesa)" mesa ;;
        esac
      fi
    done
  else
    warn "ldconfig not found; skipping runtime X11/OpenGL library check."
  fi
}

print_missing() {
  if [[ ${#MISSING_ITEMS[@]} -eq 0 ]]; then
    return 0
  fi
  warn "Missing dependencies:"
  local item
  for item in "${MISSING_ITEMS[@]}"; do
    printf '    - %s\n' "$item" >&2
  done
}

print_debian_hint() {
  printf '  Debian/Ubuntu:\n'
  printf '    sudo apt install build-essential pkg-config libasound2-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libgl1-mesa-dev libegl1-mesa-dev\n'
}

print_fedora_hint() {
  printf '  Fedora:\n'
  printf '    sudo dnf install gcc gcc-c++ make pkgconf-pkg-config alsa-lib-devel libX11-devel libXi-devel libXcursor-devel libXrandr-devel libXinerama-devel mesa-libGL-devel mesa-libEGL-devel\n'
}

print_rust_hint() {
  printf '\nRust %s.%s or newer is required to build QUAZAR:\n' "$MIN_RUST_MAJOR" "$MIN_RUST_MINOR"
  printf '  - with rustup: rustup update stable   (install rustup from https://rustup.rs or your distribution)\n'
  printf '  - or install a distribution package that provides Rust >= %s.%s\n' "$MIN_RUST_MAJOR" "$MIN_RUST_MINOR"
}

handle_arch_missing() {
  print_missing
  printf '\nArch packages to install:\n  %s\n' "${ARCH_PACKAGES[*]}"
  printf 'Command:\n  sudo pacman -S --needed --noconfirm %s\n\n' "${ARCH_PACKAGES[*]}"

  if ! command -v sudo >/dev/null 2>&1; then
    die "sudo not found. Install the packages above as root and re-run ./install.sh."
  fi

  if [[ "$ASSUME_YES" -ne 1 ]]; then
    if [[ ! -t 0 ]]; then
      die "Missing dependencies and stdin is not a terminal. Re-run with --yes to install them with pacman, or install them manually."
    fi
    local reply=""
    if ! read -r -p "Install missing packages with pacman? [y/N] " reply; then
      printf '\n' >&2
      die "Aborted: no answer received (EOF or read error). Install the packages manually and re-run ./install.sh."
    fi
    case "$reply" in
      y|Y|yes|YES) ;;
      *)
        die "Aborted (answer was not 'y'). Install the packages manually and re-run ./install.sh."
        ;;
    esac
  fi

  if ! sudo pacman -S --needed --noconfirm "${ARCH_PACKAGES[@]}"; then
    die "pacman failed to install the packages. Install them manually and re-run ./install.sh."
  fi
  hash -r
}

handle_non_arch_missing() {
  print_missing
  printf '\nNo automatic package installation is done on this distribution.\n'
  printf 'Install the missing dependencies with your package manager:\n\n'
  case " ${OS_ID} ${OS_LIKE} " in
    *" debian "*|*" ubuntu "*) print_debian_hint ;;
    *" fedora "*|*" rhel "*|*" centos "*) print_fedora_hint ;;
    *)
      print_debian_hint
      printf '\n'
      print_fedora_hint
      ;;
  esac
  print_rust_hint
  printf '\nThen re-run ./install.sh.\n'
  exit 1
}

# --- Command line -----------------------------------------------------------

while [[ $# -gt 0 ]]; do
  case "$1" in
    -y|--yes)
      ASSUME_YES=1
      ;;
    --no-deps)
      SKIP_DEPS=1
      ;;
    --uninstall)
      DO_UNINSTALL=1
      ;;
    --prefix)
      if [[ $# -lt 2 || -z "$2" ]]; then
        err "--prefix requires a non-empty directory argument"
        exit 2
      fi
      PREFIX="$2"
      shift
      ;;
    --prefix=*)
      PREFIX="${1#--prefix=}"
      if [[ -z "$PREFIX" ]]; then
        err "--prefix requires a non-empty directory argument"
        exit 2
      fi
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      err "Unknown option: $1"
      printf "Run '%s --help' for usage.\n" "$0" >&2
      exit 2
      ;;
  esac
  shift
done

if [[ "$(id -u)" -eq 0 && "${QUAZAR_ALLOW_ROOT:-0}" != "1" ]]; then
  err "Do not run this script as root (or with sudo)."
  printf 'Run it as your normal user: sudo is used only internally for pacman.\n' >&2
  exit 1
fi

normalize_prefix

# --- Uninstall --------------------------------------------------------------

if [[ "$DO_UNINSTALL" -eq 1 ]]; then
  if [[ ! -f "$SCRIPT_DIR/Makefile" ]]; then
    die "Makefile not found in $SCRIPT_DIR — run this script from the QUAZAR repository clone."
  fi
  step "Uninstall" "Removing QUAZAR from $PREFIX..."
  if ! make -C "$SCRIPT_DIR" uninstall PREFIX="$PREFIX"; then
    die "Uninstall failed. Check permissions for '$PREFIX'."
  fi
  ok "QUAZAR removed from $PREFIX."
  printf 'User data was left untouched: ~/.config/quazar and ~/.local/share/quazar\n'
  printf '(delete them manually if you really want to remove your universes).\n'
  exit 0
fi

# --- [1/4] Dependencies -----------------------------------------------------

step "1/4" "Checking dependencies..."
if [[ "$SKIP_DEPS" -eq 1 ]]; then
  warn "Skipped (--no-deps)."
else
  detect_distro
  check_dependencies
  if [[ ${#MISSING_ITEMS[@]} -eq 0 ]]; then
    ok "All build and runtime dependencies are present."
  elif [[ "$IS_ARCH" -eq 1 ]]; then
    handle_arch_missing
    check_dependencies
    if [[ ${#MISSING_ITEMS[@]} -gt 0 ]]; then
      print_missing
      if [[ "$RUST_TOO_OLD" -eq 1 ]]; then
        err "Rust ${MIN_RUST_MAJOR}.${MIN_RUST_MINOR}+ is required (cargo: ${CARGO_CURRENT:-unknown}, rustc: ${RUST_CURRENT:-unknown})."
        printf '  Update it with: rustup update   (or: sudo pacman -S rust)\n' >&2
        printf '  If both rustup and the pacman rust package are installed, make sure the rustup shims come first in PATH.\n' >&2
      fi
      die "Dependencies are still missing after pacman. Install them manually and re-run ./install.sh."
    fi
    ok "All build and runtime dependencies are present."
  else
    handle_non_arch_missing
  fi
fi

# --- [2/4] Build ------------------------------------------------------------

step "2/4" "Building QUAZAR (release)..."
if [[ ! -f "$SCRIPT_DIR/Cargo.toml" ]]; then
  die "Cargo.toml not found in $SCRIPT_DIR — run this script from the QUAZAR repository clone."
fi
cd "$SCRIPT_DIR"
printf 'Running: cargo build --release --locked (the first build downloads crates from crates.io)\n'
if ! cargo build --release --locked; then
  err "Build failed. Nothing was installed; any previously installed QUAZAR is untouched."
  exit 1
fi
if [[ ! -x "$SCRIPT_DIR/target/release/quazar" ]]; then
  die "Build finished but target/release/quazar is missing."
fi
ok "Build complete."

# --- [3/4] Install ----------------------------------------------------------

step "3/4" "Installing to $PREFIX..."
if [[ ! -f "$SCRIPT_DIR/Makefile" ]]; then
  die "Makefile not found in $SCRIPT_DIR — run this script from the QUAZAR repository clone."
fi
if ! make -C "$SCRIPT_DIR" install PREFIX="$PREFIX"; then
  err "Installation failed. Check that '$PREFIX' is writable (or choose another --prefix)."
  exit 1
fi
ok "Installed binary, desktop entry and icons under $PREFIX."

# --- [4/4] Verify -----------------------------------------------------------

step "4/4" "Verifying..."
BIN="$PREFIX/bin/quazar"
if [[ ! -x "$BIN" ]]; then
  die "Expected binary not found: $BIN"
fi
if [[ ! -f "$PREFIX/share/applications/quazar.desktop" ]]; then
  die "Expected desktop entry not found: $PREFIX/share/applications/quazar.desktop"
fi
for SIZE in 512x512 256x256 128x128; do
  if [[ ! -f "$PREFIX/share/icons/hicolor/$SIZE/apps/quazar.png" ]]; then
    die "Expected icon not found: $PREFIX/share/icons/hicolor/$SIZE/apps/quazar.png"
  fi
done

VERSION="$("$BIN" --version 2>&1)" || die "Failed to run '$BIN --version'."
ok "Version: $VERSION"

# Record the commit that was successfully installed so update.sh can detect a
# stale or partial installation even when the workspace version did not change.
if command -v git >/dev/null 2>&1; then
  INSTALLED_COMMIT="$(git -C "$SCRIPT_DIR" rev-parse HEAD 2>/dev/null || true)"
  if [[ -n "$INSTALLED_COMMIT" ]]; then
    MARKER_DIR="$PREFIX/share/quazar"
    MARKER_FILE="$MARKER_DIR/installed-commit"
    if ! mkdir -p "$MARKER_DIR"; then
      die "Failed to create $MARKER_DIR (check that '$PREFIX' is writable)."
    fi
    if ! printf '%s\n' "$INSTALLED_COMMIT" > "$MARKER_FILE"; then
      die "Failed to write $MARKER_FILE (check that '$PREFIX' is writable)."
    fi
    ok "Recorded installed commit: ${INSTALLED_COMMIT:0:12}"
  fi
fi

BIN_DIR="$PREFIX/bin"
IN_PATH=0
case ":$PATH:" in
  *":$BIN_DIR:"*) IN_PATH=1 ;;
esac

printf '\n'
if [[ "$IN_PATH" -eq 1 ]]; then
  ok "QUAZAR is ready. Run 'quazar' or launch QUAZAR from your application menu."
else
  if [[ "$BIN_DIR" == "$HOME/.local/bin" ]]; then
    PATH_LINE='export PATH="$HOME/.local/bin:$PATH"'
  else
    PATH_LINE="export PATH=\"$BIN_DIR:\$PATH\""
  fi
  warn "$BIN_DIR is not in your PATH."
  printf 'Add this line to ~/.bashrc or ~/.zshrc:\n\n'
  printf '    %s\n\n' "$PATH_LINE"
  printf 'Then open a new terminal and run: quazar\n'
  printf 'Or run it directly now: %s\n' "$BIN"
fi
