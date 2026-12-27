#!/usr/bin/env bash
# QUAZAR updater for git clones.
#
# Pulls the latest commits with "git pull --ff-only" and rebuilds and
# reinstalls QUAZAR via ./install.sh when the repository changed or the
# installed build does not match the current commit/version in Cargo.toml.
# User data in ~/.config/quazar and ~/.local/share/quazar is never touched.
set -euo pipefail

REPO_URL="https://github.com/Vlad175cm/QUAZAR"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
ASSUME_YES=0
SKIP_DEPS=0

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

ok()   { printf '%s✓%s %s\n' "$C_GREEN" "$C_RESET" "$*"; }
warn() { printf '%s!%s %s\n' "$C_YELLOW" "$C_RESET" "$*" >&2; }
err()  { printf '%serror:%s %s\n' "$C_RED" "$C_RESET" "$*" >&2; }
die()  { err "$*"; exit 1; }

usage() {
  cat <<EOF
QUAZAR updater

Usage: ./update.sh [options]

Run this from a git clone of QUAZAR. It checks that the clone is clean, pulls
the latest commits with "git pull --ff-only" and rebuilds and reinstalls
QUAZAR with ./install.sh whenever new commits were pulled or the installed
binary/commit does not match the repository. Your data in ~/.config/quazar and
~/.local/share/quazar is never touched.

Options:
  -y, --yes      Forwarded to install.sh: install missing pacman packages without asking
      --no-deps  Forwarded to install.sh: skip dependency checks
  -h, --help     Show this help and exit

Environment:
  PREFIX             Installation prefix passed through to install.sh (default: \$HOME/.local)
  QUAZAR_ALLOW_ROOT  Set to 1 to bypass the "do not run as root" check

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

repo_version() {
  local version=""
  if [[ -r "$REPO_ROOT/Cargo.toml" ]]; then
    version="$(awk -F'"' '
      /^[[:space:]]*\[workspace\.package\][[:space:]]*$/ { in_workspace_package=1; next }
      /^[[:space:]]*\[/ { in_workspace_package=0 }
      in_workspace_package && /^[[:space:]]*version[[:space:]]*=/ { print $2; exit }
    ' "$REPO_ROOT/Cargo.toml" 2>/dev/null || true)"
  fi
  if [[ -n "$version" ]]; then
    printf 'quazar %s' "$version"
  fi
}

recovery_instructions() {
  if [[ "$PREFIX" == "$HOME/.local" ]]; then
    printf 'Recovery: fix the error above and run ./install.sh manually,\n' >&2
    printf 'or re-run ./update.sh (it detects that the installed build does not match the current commit and reinstalls).\n' >&2
  else
    printf 'Recovery: fix the error above and run PREFIX="%s" ./install.sh manually,\n' "$PREFIX" >&2
    printf 'or re-run PREFIX="%s" ./update.sh (it detects that the installed build does not match the current commit and reinstalls).\n' "$PREFIX" >&2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -y|--yes)
      ASSUME_YES=1
      ;;
    --no-deps)
      SKIP_DEPS=1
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
  printf 'Run it as your normal user; sudo is used only internally for pacman by install.sh.\n' >&2
  exit 1
fi

normalize_prefix

if ! command -v git >/dev/null 2>&1; then
  die "git not found. Install git and retry."
fi

if ! REPO_ROOT="$(git -C "$SCRIPT_DIR" rev-parse --show-toplevel 2>/dev/null)"; then
  die "Not a git repository: $SCRIPT_DIR. Clone QUAZAR first: git clone $REPO_URL.git"
fi
REPO_ROOT="$(cd -- "$REPO_ROOT" && pwd)"
case "$SCRIPT_DIR/" in
  "$REPO_ROOT"/*) ;;
  *) die "update.sh must be located inside the QUAZAR git clone ($REPO_ROOT)." ;;
esac
cd "$REPO_ROOT"

CURRENT_BRANCH="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || true)"
if [[ -z "$CURRENT_BRANCH" || "$CURRENT_BRANCH" == "HEAD" ]]; then
  die "Detached HEAD: check out a branch with an upstream (e.g. git checkout main) and re-run ./update.sh."
fi

UPSTREAM="$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null || true)"
if [[ -z "$UPSTREAM" ]]; then
  die "No upstream branch configured for '$CURRENT_BRANCH'. Set one with: git branch --set-upstream-to=origin/$CURRENT_BRANCH $CURRENT_BRANCH"
fi

DIRTY="$(git status --porcelain)"
if [[ -n "$DIRTY" ]]; then
  err "Local changes found in $REPO_ROOT:"
  printf '%s\n' "$DIRTY" >&2
  printf '\nCommit or remove these changes, then re-run ./update.sh.\n' >&2
  printf 'Nothing was changed (no git stash, reset or checkout was run).\n' >&2
  exit 1
fi

BIN="$PREFIX/bin/quazar"
MARKER="$PREFIX/share/quazar/installed-commit"

read_installed_commit() {
  if [[ -r "$MARKER" ]]; then
    tr -d '[:space:]' < "$MARKER" 2>/dev/null || true
  fi
}

HAD_BINARY=0
OLD_VERSION=""
if [[ -x "$BIN" ]]; then
  HAD_BINARY=1
  OLD_VERSION="$("$BIN" --version 2>/dev/null || true)"
fi
INSTALLED_COMMIT="$(read_installed_commit)"

OLD_COMMIT="$(git rev-parse HEAD)"
printf 'Updating %s from %s...\n' "$REPO_ROOT" "$UPSTREAM"

if ! git pull --ff-only; then
  err "git pull --ff-only failed (network error or diverged history)."
  printf 'The installed version was not changed. Resolve the problem manually (git status / git log), then re-run ./update.sh.\n' >&2
  exit 1
fi

NEW_COMMIT="$(git rev-parse HEAD)"
REPO_VERSION="$(repo_version)"
if [[ -z "$REPO_VERSION" ]]; then
  die "Could not read the workspace version from $REPO_ROOT/Cargo.toml."
fi
if [[ "$NEW_COMMIT" == "$OLD_COMMIT" ]]; then
  if [[ "$HAD_BINARY" -eq 1 && "$OLD_VERSION" == "$REPO_VERSION" && "$INSTALLED_COMMIT" == "$NEW_COMMIT" ]]; then
    ok "Already up to date (${OLD_VERSION})."
    exit 0
  fi
  if [[ "$HAD_BINARY" -eq 0 ]]; then
    printf 'Already up to date, but QUAZAR is not installed at %s — installing it now.\n' "$BIN"
  elif [[ "$OLD_VERSION" != "$REPO_VERSION" ]]; then
    printf 'Installed version (%s) differs from repository (%s) — reinstalling.\n' "${OLD_VERSION:-unknown}" "$REPO_VERSION"
  else
    if [[ -n "$INSTALLED_COMMIT" ]]; then
      INSTALLED_SHORT="${INSTALLED_COMMIT:0:12}"
    else
      INSTALLED_SHORT="unknown"
    fi
    printf 'Installed build is not from the current commit (%s) — reinstalling.\n' "$INSTALLED_SHORT"
  fi
else
  printf '\nChanges:\n'
  git log --oneline "$OLD_COMMIT..$NEW_COMMIT" | sed 's/^/  /'
  printf '\n'
fi

INSTALLER="$SCRIPT_DIR/install.sh"
if [[ ! -x "$INSTALLER" ]]; then
  die "install.sh not found or not executable at $INSTALLER"
fi

INSTALL_ARGS=()
if [[ "$ASSUME_YES" -eq 1 ]]; then
  INSTALL_ARGS+=(--yes)
fi
if [[ "$SKIP_DEPS" -eq 1 ]]; then
  INSTALL_ARGS+=(--no-deps)
fi

export PREFIX
INSTALL_OK=1
if [[ ${#INSTALL_ARGS[@]} -gt 0 ]]; then
  if ! "$INSTALLER" "${INSTALL_ARGS[@]}"; then
    INSTALL_OK=0
  fi
else
  if ! "$INSTALLER"; then
    INSTALL_OK=0
  fi
fi
if [[ "$INSTALL_OK" -ne 1 ]]; then
  err "Install failed. Check the output above."
  recovery_instructions
  exit 1
fi

NEW_VERSION=""
if [[ -x "$BIN" ]]; then
  NEW_VERSION="$("$BIN" --version 2>/dev/null || true)"
fi
NEW_INSTALLED_COMMIT="$(read_installed_commit)"
if [[ "$NEW_VERSION" != "$REPO_VERSION" ]]; then
  err "Installed version (${NEW_VERSION:-unknown}) does not match repository version (${REPO_VERSION})."
  recovery_instructions
  exit 1
fi
if [[ -z "$NEW_INSTALLED_COMMIT" ]]; then
  err "Installed commit marker is missing: $MARKER"
  printf 'The installation did not record which commit it installed.\n' >&2
  recovery_instructions
  exit 1
fi
if [[ "$NEW_INSTALLED_COMMIT" != "$NEW_COMMIT" ]]; then
  err "Installed commit (${NEW_INSTALLED_COMMIT}) does not match repository HEAD (${NEW_COMMIT})."
  recovery_instructions
  exit 1
fi
printf '\n'
if [[ "$HAD_BINARY" -eq 1 ]]; then
  ok "Updated: ${OLD_VERSION:-unknown version} -> ${NEW_VERSION:-unknown version}"
else
  ok "Installed: ${NEW_VERSION:-unknown version}"
fi
printf 'User data in ~/.config/quazar and ~/.local/share/quazar was not touched.\n'
