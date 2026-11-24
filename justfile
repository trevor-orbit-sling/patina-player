set shell := ["bash", "-euo", "pipefail", "-c"]

# Full check. Runs one at a time machine-wide (several agents share this box).
check:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" just _check

_check:
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	cargo deny check
	cd app && pnpm check && pnpm build

# Fast inner loop for one crate: just quick pp-audio
quick CRATE:
	cargo clippy -p {{CRATE}} --all-targets -- -D warnings
	cargo test -p {{CRATE}}

# UI-only loop: no Rust build. Open http://localhost:1420/?mock in a browser.
ui:
	cd app && pnpm dev

bundle:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" bash -c 'cd app && pnpm tauri build --bundles appimage,deb,rpm'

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
