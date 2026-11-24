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

# Separate config, cache and state; sign in to the local Navidrome at 127.0.0.1:4533.
dev:
    mkdir -p target/dev-profile/{config,cache,state}
    cd app && XDG_CONFIG_HOME="$PWD/../target/dev-profile/config" XDG_CACHE_HOME="$PWD/../target/dev-profile/cache" XDG_STATE_HOME="$PWD/../target/dev-profile/state" PATINA_LOG=debug pnpm tauri dev

# Normal profile, intended for the user's own interactive session.
dev-real:
    cd app && PATINA_LOG=debug pnpm tauri dev

logs:
    tail -F "${XDG_STATE_HOME:-$HOME/.local/state}/patina-player/logs/patina.log"
