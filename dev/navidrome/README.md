# Local Navidrome fixture

This server is for local development only. It binds to `127.0.0.1:4533` and uses the fixed development admin account `admin` / `patina-dev-only`. Do not reuse these credentials or expose the port beyond localhost. On a fresh database, the up script creates this account through Navidrome's first-admin setup route and verifies the Subsonic token login.

`just navidrome-up` starts the pinned `docker.io/deluan/navidrome:0.64.2` container. `just navidrome-seed` generates six short tagged FLAC examples (including a three-part continuous sine album) and 100,000 tagged silent MP3s, requests a full scan, then checks Subsonic ping and library counts. `just navidrome-down` stops the container but retains its database and generated library.

All data is stored under `${XDG_DATA_HOME:-~/.local/share}/patina-player-dev/` outside the repository. The seed command replaces only the synthetic fixture directory and regenerates the small real-audio examples. The generated library has 8,000 synthetic albums and 2,000 synthetic artists; six additional FLAC tracks cover CJK, accented, multi-artist, genre, track-number, and ReplayGain tags.
