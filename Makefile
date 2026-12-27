PREFIX ?= $(HOME)/.local
DESTDIR ?=
BIN := target/release/quazar
ICON_DIR := $(DESTDIR)$(PREFIX)/share/icons/hicolor
APPS_DIR := $(DESTDIR)$(PREFIX)/share/applications

.PHONY: all build check install uninstall run assets update

all: build

build:
	cargo build --release

check:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

run: build
	"./$(BIN)"

install: build
	install -Dm755 "$(BIN)" "$(DESTDIR)$(PREFIX)/bin/quazar"
	install -Dm644 "assets/icons/quazar-512.png" "$(ICON_DIR)/512x512/apps/quazar.png"
	install -Dm644 "assets/icons/quazar-256.png" "$(ICON_DIR)/256x256/apps/quazar.png"
	install -Dm644 "assets/icons/quazar-128.png" "$(ICON_DIR)/128x128/apps/quazar.png"
	rm -f "$(ICON_DIR)/scalable/apps/quazar.svg"
	install -Dm644 "quazar.desktop" "$(APPS_DIR)/quazar.desktop"
	-@update-desktop-database "$(APPS_DIR)" >/dev/null 2>&1 || true
	-@gtk-update-icon-cache -q -t -f "$(ICON_DIR)" >/dev/null 2>&1 || true
	@echo "QUAZAR installed: $(DESTDIR)$(PREFIX)/bin/quazar"

uninstall:
	rm -f "$(DESTDIR)$(PREFIX)/bin/quazar"
	rm -f "$(ICON_DIR)/512x512/apps/quazar.png"
	rm -f "$(ICON_DIR)/256x256/apps/quazar.png"
	rm -f "$(ICON_DIR)/128x128/apps/quazar.png"
	rm -f "$(ICON_DIR)/scalable/apps/quazar.svg"
	rm -f "$(APPS_DIR)/quazar.desktop"
	rm -f "$(DESTDIR)$(PREFIX)/share/quazar/installed-commit"
	rmdir "$(DESTDIR)$(PREFIX)/share/quazar" 2>/dev/null || true
	-@update-desktop-database "$(APPS_DIR)" >/dev/null 2>&1 || true
	@echo "QUAZAR uninstalled"

update:
	"./update.sh"
