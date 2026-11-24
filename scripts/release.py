#!/usr/bin/env python3
"""Version and stage a Patina Player Linux release."""

from __future__ import annotations

import datetime as dt
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import shlex
import subprocess
import sys
import tarfile


ROOT = Path(__file__).resolve().parent.parent


def run(*args: str, capture: bool = False) -> str:
    result = subprocess.run(args, cwd=ROOT, check=True, text=True, capture_output=capture)
    return result.stdout if capture else ""


def replace_once(path: Path, pattern: str, replacement: str) -> None:
    text = path.read_text()
    updated, count = re.subn(pattern, replacement, text, count=1, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Expected one version field in {path.relative_to(ROOT)}; found {count}")
    path.write_text(updated)


def version_files(version: str) -> None:
    aur_version = version.replace("-", "_")
    replace_once(ROOT / "Cargo.toml", r'^version = "[^"]+"$', f'version = "{version}"')
    library_manifest = ROOT / "crates/pp-library/Cargo.toml"
    replace_once(library_manifest, r'^(pp-subsonic = \{ path = "\.\./pp-subsonic", version = ")[^"]+(" \})$', rf'\g<1>{version}\g<2>')
    replace_once(ROOT / "app/src-tauri/tauri.conf.json", r'^  "version": "[^"]+",$', f'  "version": "{version}",')
    package = ROOT / "app/package.json"
    data = json.loads(package.read_text())
    data["version"] = version
    package.write_text(json.dumps(data, indent=2) + "\n")

    meta = ROOT / "packaging/io.github.trevororbitsling.PatinaPlayer.metainfo.xml"
    text = meta.read_text()
    text = re.sub(r'(releases/download/v)[^/]+(/screenshots/)', rf'\g<1>{version}\g<2>', text)
    release = f'    <release version="{version}" date="{dt.date.today().isoformat()}" />'
    if f'<release version="{version}" ' not in text:
        text = re.sub(r'  <releases>\n', f'  <releases>\n{release}\n', text, count=1)
    meta.write_text(text)

    for recipe in (ROOT / "packaging/aur/patina-player/PKGBUILD", ROOT / "packaging/aur/patina-player-bin/PKGBUILD"):
        replace_once(recipe, r'^pkgver=.*$', f'pkgver={aur_version}')

    changelog = ROOT / "CHANGELOG.md"
    old = changelog.read_text()
    heading = f"## {version} — {dt.date.today().isoformat()}"
    if heading not in old:
        changelog.write_text(old.replace("Notable changes to Patina Player are documented here.\n", f"Notable changes to Patina Player are documented here.\n\n{heading}\n\n- Release candidate; see the staged artifacts and release notes.\n", 1))


def make_source_tarball(version: str, destination: Path) -> None:
    tracked = run("git", "ls-files", "-z", capture=True).split("\0")
    prefix = f"patina-player-{version}"
    with destination.open("wb") as raw:
        with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for name in tracked:
                    if not name or name.startswith(("target/", "app/node_modules/", "dist/", "packaging/aur/")):
                        continue
                    path = ROOT / name
                    if path.is_file():
                        info = archive.gettarinfo(str(path), arcname=f"{prefix}/{name}")
                        info.mtime = 0
                        info.uid = info.gid = 0
                        info.uname = info.gname = ""
                        with path.open("rb") as source:
                            archive.addfile(info, source)


def update_aur(version: str, source_tar: Path, deb: Path) -> None:
    aur_version = version.replace("-", "_")
    source_sha = hashlib.sha256(source_tar.read_bytes()).hexdigest()
    deb_sha = hashlib.sha256(deb.read_bytes()).hexdigest()
    license_sha = hashlib.sha256((ROOT / "LICENSE").read_bytes()).hexdigest()
    source_dir = ROOT / "packaging/aur/patina-player"
    source_pkg = source_dir / "PKGBUILD"
    text = source_pkg.read_text()
    text = re.sub(r'^source=\(.*$', f'source=("$pkgname-$pkgver.tar.gz::$url/releases/download/v{version}/patina-player-{version}.tar.gz")', text, count=1, flags=re.MULTILINE)
    text = re.sub(r"^sha256sums=.*$", f"sha256sums=('{source_sha}')", text, count=1, flags=re.MULTILINE)
    source_pkg.write_text(text)

    bin_dir = ROOT / "packaging/aur/patina-player-bin"
    bin_pkg = bin_dir / "PKGBUILD"
    text = bin_pkg.read_text()
    text = re.sub(r'^sha256sums=.*$', f"sha256sums=('{deb_sha}' '{license_sha}')", text, count=1, flags=re.MULTILINE)
    bin_pkg.write_text(text)

    for folder, source, sums in ((source_dir, f"$pkgname-{aur_version}.tar.gz::https://github.com/trevor-orbit-sling/patina-player/releases/download/v{version}/patina-player-{version}.tar.gz", [source_sha]),
                                 (bin_dir, f"patina-player-{aur_version}.deb::https://github.com/trevor-orbit-sling/patina-player/releases/download/v{version}/{deb.name.replace(' ', '%20')}", [deb_sha, license_sha])):
        srcinfo = folder / ".SRCINFO"
        lines = srcinfo.read_text().splitlines()
        result = []
        source_index = checksum_index = 0
        for line in lines:
            if line.startswith("\tpkgver = "):
                line = f"\tpkgver = {aur_version}"
            elif line.startswith("\tsource = "):
                if source_index == 0:
                    line = f"\tsource = {source}"
                elif folder == bin_dir and source_index == 1:
                    line = f"\tsource = LICENSE::https://github.com/trevor-orbit-sling/patina-player/raw/refs/tags/v{version}/LICENSE"
                source_index += 1
            elif line.startswith("\tsha256sums = "):
                line = f"\tsha256sums = {sums[checksum_index]}"
                checksum_index += 1
            result.append(line)
        srcinfo.write_text("\n".join(result) + "\n")


def copy_one(pattern: str, stage: Path, name: str) -> Path:
    """Copy the single bundle matching pattern into stage under a space-free name."""
    matches = sorted(ROOT.glob(pattern))
    if len(matches) != 1 or not matches[0].is_file():
        raise SystemExit(f"Expected exactly one bundle matching {pattern}; found {len(matches)}")
    target = stage / name
    shutil.copy2(matches[0], target)
    return target


def main() -> None:
    prepare_only = len(sys.argv) == 3 and sys.argv[2] == "--prepare-only"
    if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and not prepare_only):
        raise SystemExit("usage: release.py VERSION [--prepare-only]")
    version = sys.argv[1]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", version):
        raise SystemExit(f"Invalid release version: {version}")

    version_files(version)
    if prepare_only:
        return
    run("appstreamcli", "validate", "--pedantic", "--no-net", "--override=cid-contains-uppercase-letter=info", "packaging/io.github.trevororbitsling.PatinaPlayer.metainfo.xml")

    stage = ROOT / "dist" / version
    stage.mkdir(parents=True, exist_ok=True)
    artifacts = [
        copy_one("target/release/bundle/appimage/*.AppImage", stage, f"patina-player-{version}-x86_64.AppImage"),
        copy_one("target/release/bundle/deb/*.deb", stage, f"patina-player_{version}_amd64.deb"),
        copy_one("target/release/bundle/rpm/*.rpm", stage, f"patina-player-{version}-1.x86_64.rpm"),
    ]
    source_tar = stage / f"patina-player-{version}.tar.gz"
    make_source_tarball(version, source_tar)
    artifacts.append(source_tar)

    # The binary release archive carries the installable Debian payload for
    # downstream packagers and a copy of the matching license.
    bin_tar = stage / f"patina-player-bin-{version}-x86_64.tar.gz"
    deb = next(path for path in artifacts if path.suffix == ".deb")
    with tarfile.open(bin_tar, "w:gz") as archive:
        archive.add(deb, arcname=deb.name)
        license_file = ROOT / "LICENSE"
        if license_file.is_file():
            archive.add(license_file, arcname="LICENSE")
    artifacts.append(bin_tar)

    update_aur(version, source_tar, deb)

    sums = stage / "SHA256SUMS"
    rows = []
    for path in sorted(artifacts, key=lambda item: item.name):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        rows.append(f"{digest}  {path.name}")
    sums.write_text("\n".join(rows) + "\n")

    config = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "patina-player-release"
    config.mkdir(parents=True, exist_ok=True)
    secret_key = config / "minisign.key"
    public_key = ROOT / "packaging/minisign.pub"
    if shutil.which("minisign"):
        generate = ["minisign", "-G", "-s", str(secret_key), "-p", str(public_key), "-W"]
        sign = ["minisign", "-S", "-s", str(secret_key), "-m", str(sums)]
        verify = ["minisign", "-V", "-p", str(public_key), "-m", str(sums)]
    elif shutil.which("podman") and secret_key.exists() and public_key.exists():
        # No host minisign: run Fedora's minisign in a throwaway container; key mounted read-only.
        base = ["podman", "run", "--rm", "-v", f"{secret_key}:/k/minisign.key:ro,Z", "-v", f"{public_key}:/k/minisign.pub:ro,Z",
                "-v", f"{sums.parent}:/d:Z", "registry.fedoraproject.org/fedora:latest", "sh", "-c"]
        tool = "dnf -q -y install minisign >/dev/null && "
        generate = None
        sign = base + [tool + "minisign -S -s /k/minisign.key -m /d/SHA256SUMS && minisign -V -p /k/minisign.pub -m /d/SHA256SUMS"]
        verify = None
    else:
        raise SystemExit("minisign (or podman with an existing key) is required; install it and rerun just release VERSION")
    if generate and (not secret_key.exists() or not public_key.exists()):
        secret_key.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(generate, check=True, cwd=ROOT)
        secret_key.chmod(0o600)
    subprocess.run(sign, check=True, cwd=ROOT)
    if verify:
        subprocess.run(verify, check=True, cwd=ROOT)

    for recipe_dir in ("packaging/aur/patina-player", "packaging/aur/patina-player-bin"):
        recipe = ROOT / recipe_dir
        # Regenerate canonical metadata where makepkg is available. SRCINFO is
        # also updated deterministically above on Fedora hosts without makepkg.
        if shutil.which("makepkg"):
            result = subprocess.run(["makepkg", "--printsrcinfo"], cwd=recipe, check=True, text=True, capture_output=True)
            (recipe / ".SRCINFO").write_text(result.stdout)

    print(f"Release artifacts staged in {stage.relative_to(ROOT)}")
    if public_key.exists():
        print("Minisign public key:")
        print(public_key.read_text().strip())
    files = " ".join(shlex.quote(str(path.relative_to(ROOT))) for path in [*artifacts, sums, stage / "SHA256SUMS.minisig"])
    print("\nAfter review, publish manually with:")
    print(f"gh release create v{version} {files} --title 'Patina Player {version}' --notes-file CHANGELOG.md")


if __name__ == "__main__":
    main()
