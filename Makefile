.PHONY: client server all prism-import container-build release clean

VERSION := $(shell tr -d '[:space:]' < VERSION)
PRISM_DIR := $(CURDIR)/.toolchains/prismlauncher
CLIENT_ZIP := dist/itmc-atm10-$(VERSION)-client.zip

client:
	python3 scripts/build.py client

server:
	python3 scripts/build.py server

all:
	python3 scripts/build.py all

prism-import: client
	@mkdir -p "$(PRISM_DIR)/icons"
	@cp assets/icon.png "$(PRISM_DIR)/icons/itmc-atm10.png"
	"$(PRISM_DIR)/PrismLauncher" -d "$(PRISM_DIR)" --import "$(CURDIR)/$(CLIENT_ZIP)"

container-build:
	podman build --platform linux/amd64 --build-arg VERSION=$(VERSION) -t ghcr.io/nixigaj/itmc-modpack:$(VERSION) -t ghcr.io/nixigaj/itmc-modpack:latest -f Containerfile .

release:
	@test -n "$(V)" || (echo "Usage: make release V=0.1.0" >&2; exit 1)
	./scripts/release.sh "$(V)"

clean:
	rm -rf build dist
