set shell := ["bash", "-euo", "pipefail", "-c"]

# Full check. Runs one at a time machine-wide (several agents share this box).
check:
	flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" just _check

_check:
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	cargo deny check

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
	PP_HEADLESS_SIZE=1744x921 tools/proof/headless.sh /usr/bin/python3 app-native/proof/interactions.py "$@"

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

logs:
    tail -F "${XDG_STATE_HOME:-$HOME/.local/state}/patina-player/logs/patina.log"
