.PHONY: client client-cf server all prism-bootstrap prism-import migrator container-build release clean

VERSION := $(shell tr -d '[:space:]' < VERSION)
PRISM_DIR := $(CURDIR)/.toolchains/prismlauncher
PRISM_ZIP := dist/itmc-atm10-$(VERSION)-prism.zip
CF_ZIP := dist/itmc-atm10-$(VERSION)-client.zip

client:
	python3 scripts/build.py client

client-cf:
	python3 scripts/build.py client-cf

server:
	python3 scripts/build.py server

all:
	python3 scripts/build.py all

# Run once (or after bumping ATM10 base version in pack.toml) to fetch all ATM10 CurseForge mods via PrismLauncher
prism-bootstrap: client-cf
	"$(PRISM_DIR)/PrismLauncher" -d "$(PRISM_DIR)" --import "$(CURDIR)/$(CF_ZIP)"

# Test-import the final native PrismLauncher .zip into the local portable PrismLauncher
prism-import: client
	"$(PRISM_DIR)/PrismLauncher" -d "$(PRISM_DIR)" --import "$(CURDIR)/$(PRISM_ZIP)"

migrator:
	cargo build --release --manifest-path tools/itmc-migrator/Cargo.toml

container-build:
	podman build --platform linux/amd64 --build-arg VERSION=$(VERSION) -t ghcr.io/nixigaj/itmc-modpack:$(VERSION) -t ghcr.io/nixigaj/itmc-modpack:latest -f Containerfile .

release:
	@test -n "$(V)" || (echo "Usage: make release V=0.1.0" >&2; exit 1)
	./scripts/release.sh "$(V)"

clean:
	rm -rf build dist
