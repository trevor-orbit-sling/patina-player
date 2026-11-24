set shell := ["bash", "-euo", "pipefail", "-c"]

check:
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	cargo deny check
	cd app && pnpm check && pnpm build

bundle:
	cd app && pnpm tauri build --bundles appimage,deb,rpm

navidrome-up:
	./dev/navidrome/navidrome.sh up

navidrome-seed:
	./dev/navidrome/generate-library.py
	./dev/navidrome/navidrome.sh scan
	./dev/navidrome/verify-api.py

navidrome-down:
	./dev/navidrome/navidrome.sh down

install-test:
	./scripts/install-test.sh

release VERSION:
	./scripts/release.sh "{{VERSION}}"

# Run the app in development mode (opens a window)
run:
    cd app && pnpm tauri dev
