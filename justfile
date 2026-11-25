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
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" bash -c 'cargo clippy -p {{CRATE}} --all-targets -- -D warnings && cargo test -p {{CRATE}}'

# Run any cargo command under the machine-wide one-build-at-a-time lock: just cargo build --release -p x
cargo +ARGS:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" cargo {{ARGS}}

# Drive the native UI with a virtual pointer against the seeded local Navidrome.
[positional-arguments]
native-interactions *ARGS:
	CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 just cargo build -p patina-player-native --bin patina-player-native --example np_fixture
	PP_HEADLESS_SIZE=1744x921 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/interactions.py "$@"

# UI-only loop: no Rust build. Open http://localhost:1420/?mock in a browser.
ui:
	cd app && pnpm dev

bundle:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" ./scripts/package-native.sh

# Build the distributable native executable against Ubuntu 22.04's glibc baseline.
native-release-build:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" ./scripts/build-native-release.sh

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
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" ./scripts/release.sh "{{VERSION}}"

install-matrix STAGE:
	./scripts/install-test.sh "{{STAGE}}"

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
