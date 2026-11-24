#!/usr/bin/env python3
import hashlib
import json
import os
import subprocess
from pathlib import Path
import urllib.parse

BASE = "http://127.0.0.1:4533/rest"
USER, PASSWORD, VERSION = "admin", "patina-dev-only", "1.16.1"
salt = "patinadev"
token = hashlib.md5((PASSWORD + salt).encode()).hexdigest()


def api(method, **params):
    query = {"u": USER, "t": token, "s": salt, "v": VERSION, "c": "patina-player-dev", "f": "json", **params}
    url = f"{BASE}/{method}.view?{urllib.parse.urlencode(query)}"
    response = subprocess.check_output(["curl", "--fail", "--silent", "--show-error", "--max-time", "60", url])
    doc = json.loads(response)["subsonic-response"]
    if doc.get("status") != "ok":
        raise RuntimeError(f"{method}: {doc}")
    return doc


ping = api("ping")
assert ping["status"] == "ok"
albums = []
offset = 0
while True:
    page = api("getAlbumList2", type="alphabeticalByName", size=500, offset=offset).get("albumList2", {}).get("album", [])
    albums.extend(page)
    if len(page) < 500:
        break
    offset += len(page)
album_count = len(albums)
song_count = sum(int(album.get("songCount", 0)) for album in albums)
artist_doc = api("getArtists").get("artists", {}).get("index", [])
artist_count = sum(len(index.get("artist", [])) for index in artist_doc)
report = (
    f"Subsonic ping: {ping['status']}\n"
    f"getAlbumList2: {album_count} albums, {song_count} songs (sum of returned songCount)\n"
    f"getArtists: {artist_count} artists\n"
)
print(report, end="")
proof_dir = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "patina-player-dev" / "proof"
proof_dir.mkdir(parents=True, exist_ok=True)
(proof_dir / "subsonic-api.txt").write_text(report)
repo_proof_dir = Path(__file__).resolve().parents[2] / "dev" / "proof"
repo_proof_dir.mkdir(parents=True, exist_ok=True)
(repo_proof_dir / "subsonic-api.txt").write_text(report)
