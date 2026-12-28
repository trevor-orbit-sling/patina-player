#!/usr/bin/env python3
"""Install a Windows or macOS package, start the app, capture its first window and uninstall it.

Meant for disposable CI machines: it installs into, and removes from, the current user's account.
The app runs with a temporary PATINA_CONFIG_DIR.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import time


EXE = "patina-player-native"
FIRST_FRAME = "PATINA_FIRST_FRAME"
FRAME_TIMEOUT = 90
PAINT_TIMEOUT = 30
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7E0C5C1B-3F0B-4B62-9C55-5B8E3D1A6F42}_is1"
WINDOWS_CAPTURE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bitmap = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$bitmap.Save($env:CAPTURE_PNG, [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Save($env:CAPTURE_BMP, [System.Drawing.Imaging.ImageFormat]::Bmp)
"""


class SmokeFailure(Exception):
    pass


def capture(png: Path) -> tuple[int, int, list[bytes]]:
    """Save the screen as PNG and return its width, height and every third pixel in each direction."""
    bmp = png.with_suffix(".bmp")
    if os.name == "nt":
        subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_CAPTURE], check=True,
                       env={**os.environ, "CAPTURE_PNG": str(png), "CAPTURE_BMP": str(bmp)}, timeout=60)
    else:
        subprocess.run(["screencapture", "-x", str(png)], check=True, timeout=60)
        subprocess.run(["sips", "-s", "format", "bmp", str(png), "--out", str(bmp)], check=True, timeout=60,
                       stdout=subprocess.DEVNULL)
    data = bmp.read_bytes()
    bmp.unlink()
    return sample_bmp(data)


def sample_bmp(data: bytes) -> tuple[int, int, list[bytes]]:
    start = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    height = abs(height)
    bits = struct.unpack_from("<H", data, 28)[0]
    if data[:2] != b"BM" or bits not in (24, 32):
        raise SmokeFailure(f"Unexpected screenshot format ({bits} bits per pixel)")
    size = bits // 8
    stride = (width * size + 3) // 4 * 4
    return width, height, [data[at:at + 3] for y in range(0, height, 3)
                           for at in range(start + y * stride, start + y * stride + width * size, 3 * size)]


def window_painted(before: tuple[int, int, list[bytes]], after: tuple[int, int, list[bytes]]) -> bool:
    """The app covers a good part of the screen with more than a blank rectangle."""
    if before[:2] != after[:2]:
        raise SmokeFailure("The screen size changed during the test")
    changed = [new for old, new in zip(before[2], after[2]) if old != new]
    return len(changed) > len(after[2]) // 10 and len(set(changed)) >= 8


def launch(exe: Path, proof: Path, name: str, **extra: str) -> None:
    """Start the app, wait for its first frame and a painted window, then stop it."""
    log = proof / f"{name}.log"
    before = capture(proof / f"{name}-before.png")
    with tempfile.TemporaryDirectory(prefix="patina-smoke-", ignore_cleanup_errors=True) as profile:
        env = {**os.environ, "PATINA_CONFIG_DIR": str(Path(profile) / "config"), "PATINA_FRAME_PROBE": "1",
               "RUST_BACKTRACE": "1", **extra}
        # A Windows program without a console still writes to a stderr handle it is given.
        with log.open("wb") as stderr:
            app = subprocess.Popen([str(exe)], stdin=subprocess.DEVNULL, stdout=stderr, stderr=stderr, env=env)
        try:
            def wait(seconds: int, done, problem: str) -> None:
                deadline = time.monotonic() + seconds
                while not done():
                    if app.poll() is not None:
                        raise SmokeFailure(f"The app exited early with status {app.returncode}")
                    if time.monotonic() > deadline:
                        # An error message on the screen explains more than a missing frame.
                        capture(proof / f"{name}-failed.png")
                        raise SmokeFailure(problem)
                    time.sleep(0.5)

            wait(FRAME_TIMEOUT, lambda: FIRST_FRAME in log.read_text(errors="replace"),
                 f"No first frame within {FRAME_TIMEOUT} seconds")
            wait(PAINT_TIMEOUT, lambda: window_painted(before, capture(proof / f"{name}.png")),
                 "The app reported a frame, but no painted window appeared in the screenshot")
            time.sleep(3)
            if app.poll() is not None:
                raise SmokeFailure(f"The app exited after its first frame with status {app.returncode}")
            # The first capture can catch the window while it is still fading in.
            if not window_painted(before, capture(proof / f"{name}.png")):
                raise SmokeFailure("The window was gone 3 seconds after it was painted")
        finally:
            if app.poll() is None:
                if os.name == "nt":
                    # The first start runs the app in a second process.
                    subprocess.run(["taskkill", "/PID", str(app.pid), "/T", "/F"], check=False, timeout=30)
                else:
                    app.kill()
            app.wait(timeout=30)
            print(f"--- {name}: output of the app ---\n{log.read_text(errors='replace')}--- end ---", flush=True)
    if os.name == "nt":
        wait_until_unused(exe)
    print(f"{name}: first frame drawn and window painted", flush=True)


def note(message: str, level: str = "notice") -> None:
    print(f"::{level}::{message}", flush=True)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as file:
            file.write(f"- {message}\n")


def wait_until_unused(exe: Path) -> None:
    """On its first start the app may run in a second process, which closes just after the first."""
    deadline = time.monotonic() + 30
    while True:
        try:
            # Windows refuses to open a running program for writing.
            exe.open("r+b").close()
            return
        except PermissionError:
            if time.monotonic() > deadline:
                raise SmokeFailure("The app was still running 30 seconds after it was stopped") from None
            time.sleep(0.5)


def wait_until_gone(path: Path) -> None:
    deadline = time.monotonic() + 60
    while path.exists():
        if time.monotonic() > deadline:
            raise SmokeFailure(f"Uninstalling left {path}")
        time.sleep(0.5)


def smoke_windows(package: Path, proof: Path, mesa: Path | None) -> None:
    import winreg

    folder = Path(os.environ["LOCALAPPDATA"]) / "Programs/Patina Player"
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Patina Player.lnk"
    quiet = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    subprocess.run([str(package), *quiet, f"/LOG={proof / 'install.log'}"], check=True, timeout=300)
    for path in (folder / f"{EXE}.exe", folder / "LICENSE.txt", shortcut):
        if not path.is_file():
            raise SmokeFailure(f"The installer did not create {path}")
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY) as key:
        print("Installed version:", winreg.QueryValueEx(key, "DisplayVersion")[0])

    added = []
    try:
        # As installed: OpenGL if this system has it, otherwise the app's own software renderer.
        launch(folder / f"{EXE}.exe", proof, "windows")
        note("Windows: the installed app drew its first window, with OpenGL or its software fallback.")
        if mesa is not None:
            # Hosted runners have no graphics card, so Mesa stands in for a graphics driver. It is never
            # part of the package. If OpenGL fails here, the app replaces itself, which counts as an early exit.
            for dll in mesa.glob("*.dll"):
                added.append(Path(shutil.copy2(dll, folder)))
            launch(folder / f"{EXE}.exe", proof, "windows-opengl", PATINA_RENDERER="opengl")
            note("Windows: the installed app drew its first window with OpenGL, using Mesa's software driver.")
    finally:
        for dll in added:
            dll.unlink()

    subprocess.run([str(folder / "unins000.exe"), *quiet], check=True, timeout=300)
    # The uninstaller finishes from a temporary copy of itself.
    wait_until_gone(folder)
    wait_until_gone(shortcut)
    try:
        winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY).Close()
    except FileNotFoundError:
        note("Windows: silent install and uninstall left no program files, shortcut or registry entry.")
    else:
        raise SmokeFailure("Uninstalling left the entry in Installed apps")


def smoke_macos(package: Path, proof: Path) -> None:
    machine = os.uname().machine
    with tempfile.TemporaryDirectory(prefix="patina-smoke-") as temporary:
        mount = Path(temporary) / "image"
        mount.mkdir()
        subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", str(mount), str(package)],
                       check=True, timeout=300)
        try:
            if os.readlink(mount / "Applications") != "/Applications":
                raise SmokeFailure("The disk image has no Applications shortcut")
            app = Path(temporary) / "Applications/Patina Player.app"
            subprocess.run(["ditto", str(mount / app.name), str(app)], check=True, timeout=300)
        finally:
            subprocess.run(["hdiutil", "detach", "-force", str(mount)], check=True, timeout=120)
        exe = app / "Contents/MacOS" / EXE
        subprocess.run(["plutil", "-lint", str(app / "Contents/Info.plist")], check=True)
        subprocess.run(["lipo", str(exe), "-verify_arch", "arm64", "x86_64"], check=True)
        subprocess.run(["codesign", "--verify", "--strict", "--verbose=2", str(app)], check=True)
        # Expected to be rejected until the app is signed and notarised. Kept in the log as a record.
        subprocess.run(["spctl", "--assess", "--type", "execute", "--verbose=2", str(app)], check=False)
        launch(exe, proof, f"macos-{machine}")
    note(f"macOS ({machine}): the app from the disk image drew its first window.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("system", choices=("windows", "macos"))
    parser.add_argument("package", type=Path)
    parser.add_argument("proof", type=Path, help="folder for screenshots and logs")
    parser.add_argument("--mesa", type=Path, help="Windows: folder with Mesa's OpenGL DLLs, used to test OpenGL")
    args = parser.parse_args()
    args.proof.mkdir(parents=True, exist_ok=True)
    proof = args.proof.resolve()
    try:
        if args.system == "windows":
            smoke_windows(args.package.resolve(), proof, args.mesa)
        else:
            smoke_macos(args.package.resolve(), proof)
    except SmokeFailure as failure:
        note(f"{args.system}: {failure}", "error")
        raise SystemExit(1) from failure


if __name__ == "__main__":
    main()
