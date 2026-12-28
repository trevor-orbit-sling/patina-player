#!/usr/bin/env python3
"""Version, stage and sign a Patina Player release."""

from __future__ import annotations

import argparse
import datetime as dt
import gzip
import hashlib
import platform
from pathlib import Path
import re
import shutil
import subprocess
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
    manifest = ROOT / "Cargo.toml"
    replace_once(manifest, r'^version = "[^"]+"$', f'version = "{version}"')
    for member in [ROOT / "app-native/Cargo.toml", *ROOT.glob("crates/*/Cargo.toml")]:
        # Only version constraints on path dependencies follow the workspace version.
        text = member.read_text()
        updated = re.sub(r'^(pp-[\w-]+ = \{(?=[^}]*path = )[^}]*?version = ")[^"]+',
                         rf'\g<1>{version}', text, flags=re.MULTILINE)
        if updated != text:
            member.write_text(updated)
    run("cargo", "update", "--workspace")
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


PROOF_EVIDENCE = (".png", ".webp", ".jpg", ".jpeg", ".gif", ".xwd", ".log", ".json", ".gz", ".txt", ".wav", ".flac", ".mp3")


def is_proof_evidence(name: str) -> bool:
    """Screenshots, logs and traces under proof folders are review evidence, not source."""
    parts = name.split("/")
    return any(part in ("proof", "proofs") for part in parts[:-1]) and name.lower().endswith(PROOF_EVIDENCE)


def make_source_tarball(version: str, destination: Path) -> None:
    tracked = run("git", "ls-files", "-z", capture=True).split("\0")
    prefix = f"patina-player-{version}"
    with destination.open("wb") as raw:
        with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for name in tracked:
                    if not name or name.startswith(("target/", "dist/", "packaging/aur/")):
                        continue
                    if is_proof_evidence(name):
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

    for folder, source, sums in ((source_dir, f"patina-player-{aur_version}.tar.gz::https://github.com/trevor-orbit-sling/patina-player/releases/download/v{version}/patina-player-{version}.tar.gz", [source_sha]),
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


DEB_ARCH = {"x86_64": "amd64", "aarch64": "arm64"}


def binary_names(version: str, arch: str) -> tuple[str, str, str, str]:
    return (
        f"patina-player-{version}-{arch}.AppImage",
        f"patina-player_{version}_{DEB_ARCH[arch]}.deb",
        f"patina-player-{version}-1.{arch}.rpm",
        f"patina-player-bin-{version}-{arch}.tar.gz",
    )


WINDOWS_ARCH = "windows-x86_64"
MACOS_ARCH = "macos-universal"


def desktop_names(version: str) -> dict[str, str]:
    """Windows and macOS packages, built by .github/workflows/desktop-packages.yml."""
    return {
        WINDOWS_ARCH: f"patina-player-{version}-{WINDOWS_ARCH}-setup.exe",
        MACOS_ARCH: f"patina-player-{version}-{MACOS_ARCH}.dmg",
    }


def stage_packages(version: str, arch: str, stage: Path, include_source: bool) -> None:
    appimage, deb, rpm, binary_tar = binary_names(version, arch)
    target = ROOT / "target"
    stage.mkdir(parents=True, exist_ok=True)
    shutil.copy2(target / appimage, stage / appimage)
    shutil.copy2(target / "debian" / deb, stage / deb)
    shutil.copy2(target / "generate-rpm" / rpm.replace("player-", "player-native-", 1), stage / rpm)
    with tarfile.open(stage / binary_tar, "w:gz") as archive:
        archive.add(stage / deb, arcname=deb)
        archive.add(ROOT / "LICENSE", arcname="LICENSE")

    if include_source:
        source = stage / f"patina-player-{version}.tar.gz"
        make_source_tarball(version, source)
        if arch == "x86_64":  # The AUR binary recipe targets official Arch Linux.
            update_aur(version, source, stage / deb)
            if shutil.which("makepkg"):
                for recipe in (ROOT / "packaging/aur").glob("*/PKGBUILD"):
                    info = subprocess.check_output(["makepkg", "--printsrcinfo"], cwd=recipe.parent)
                    recipe.with_name(".SRCINFO").write_bytes(info)


def sign_packages(version: str, arches: list[str], stage: Path, desktop: bool = False) -> None:
    names = [f"patina-player-{version}.tar.gz"]
    for arch in arches:
        names.extend(binary_names(version, arch))
    if desktop:
        names.extend(desktop_names(version).values())
    missing = [name for name in names if not (stage / name).is_file()]
    if missing:
        raise SystemExit(f"Missing from {stage}: {', '.join(missing)}")
    rows = []
    for name in sorted(names):
        digest = hashlib.sha256((stage / name).read_bytes()).hexdigest()
        rows.append(f"{digest}  {name}")
    (stage / "SHA256SUMS").write_text("\n".join(rows) + "\n")
    run("scripts/sign-release.sh", str(stage), "SHA256SUMS", *names)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", metavar="VERSION")
    parser.add_argument("--arch", choices=DEB_ARCH, action="append",
                        help="native package architecture (repeat to sign a combined release)")
    parser.add_argument("--desktop", action="store_true",
                        help="with --sign-only, also sign the staged Windows and macOS packages")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--prepare-only", action="store_true", help="set source and recipe versions before building")
    modes.add_argument("--stage-only", action="store_true", help="stage unsigned native bundles (x86_64 also stages source)")
    modes.add_argument("--sign-only", action="store_true", help="checksum, sign and verify already staged bundles")
    args = parser.parse_args()
    arches = args.arch or [platform.machine()]
    # Setting the version also runs on Windows and macOS, which name their processors differently.
    if not args.prepare_only and (len(set(arches)) != len(arches) or any(arch not in DEB_ARCH for arch in arches)):
        parser.error("unsupported or duplicate architecture")
    if len(arches) != 1 and not args.sign_only:
        parser.error("only --sign-only accepts multiple architectures")
    if args.desktop and not args.sign_only:
        parser.error("--desktop needs --sign-only")
    version = args.version
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", version):
        parser.error(f"invalid release version: {version}")
    if args.prepare_only:
        version_files(version)
        return

    stage = ROOT / "dist" / version
    if not args.sign_only:
        stage_packages(version, arches[0], stage, include_source=arches[0] == "x86_64" or not args.stage_only)
    if not args.stage_only:
        sign_packages(version, arches, stage, args.desktop)
    print(f"Release artifacts staged in {stage.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
