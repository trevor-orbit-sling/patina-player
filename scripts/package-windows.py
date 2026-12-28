#!/usr/bin/env python3
"""Check the Windows executable and build its Inno Setup installer.

Set ISCC to the Inno Setup 7 command-line compiler if it is not in the default folder.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shlex
import struct
import subprocess

from release import WINDOWS_ARCH, desktop_names


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_ISCC = r"C:\Program Files\Inno Setup 7\ISCC.exe"
AMD64 = 0x8664
GUI_SUBSYSTEM = 2
CPP_RUNTIME = re.compile(r"(vcruntime|msvcp|concrt|vcomp|ucrtbased|api-ms-win-crt-)")


def imported_dlls(data: bytes, header: int) -> list[str]:
    """Names in the import and delay-import tables of a 64-bit PE file."""
    sections = []
    count, optional_size = struct.unpack_from("<H12xH", data, header + 6)
    table = header + 24 + optional_size
    for index in range(count):
        size, start, raw_size, raw = struct.unpack_from("<4I", data, table + 40 * index + 8)
        sections.append((start, max(size, raw_size), raw))

    def offset(address: int) -> int:
        for start, size, raw in sections:
            if start <= address < start + size:
                return address - start + raw
        raise SystemExit("The program has a damaged import table")

    names = set()
    # Data directory entry, descriptor size and position of the DLL name in each descriptor.
    for entry, size, field in ((1, 20, 12), (13, 32, 4)):
        address = struct.unpack_from("<I", data, header + 24 + 112 + 8 * entry)[0]
        if not address:
            continue
        position = offset(address)
        while name := struct.unpack_from("<I", data, position + field)[0]:
            start = offset(name)
            names.add(data[start:data.index(0, start)].decode("ascii").lower())
            position += size
    return sorted(names)


def check_executable(exe: Path) -> None:
    data = exe.read_bytes()
    header = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[header:header + 4] != b"PE\0\0":
        raise SystemExit(f"{exe} is not a Windows program")
    if struct.unpack_from("<H", data, header + 4)[0] != AMD64:
        raise SystemExit(f"{exe} is not an x86_64 program")
    if struct.unpack_from("<H", data, header + 24 + 68)[0] != GUI_SUBSYSTEM:
        raise SystemExit(f"{exe} would open a console window; build it with windows_subsystem = \"windows\"")
    dlls = imported_dlls(data, header)
    print("Imported DLLs:", *dlls, sep="\n  ")
    if runtime := [name for name in dlls if CPP_RUNTIME.match(name)]:
        raise SystemExit(f"{exe} needs the Visual C++ runtime ({', '.join(runtime)}); "
                         "build it with -C target-feature=+crt-static")
    if os.name == "nt":
        # API sets (api-ms-win-*, ext-ms-*) are resolved by the loader and have no file of their own.
        system = Path(os.environ["SystemRoot"]) / "System32"
        foreign = [name for name in dlls
                   if not name.startswith(("api-ms-win-", "ext-ms-")) and not (system / name).is_file()]
        if foreign:
            raise SystemExit(f"{exe} needs DLLs that Windows does not provide: {', '.join(foreign)}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", metavar="VERSION")
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    check_executable(args.exe)
    args.out.mkdir(parents=True, exist_ok=True)
    installer = args.out / desktop_names(args.version)[WINDOWS_ARCH]
    iscc = os.environ.get("ISCC", DEFAULT_ISCC)
    command = shlex.split(iscc) if os.name != "nt" else [iscc]
    defines = {
        "AppVersion": args.version,
        "NumericVersion": args.version.split("-")[0],
        "SourceExe": args.exe.resolve(),
        "OutputDir": args.out.resolve(),
        "OutputName": installer.stem,
    }
    subprocess.run([*command, *(f"/D{name}={value}" for name, value in defines.items()),
                    r"packaging\windows\patina-player.iss"], cwd=ROOT, check=True)
    if not installer.is_file():
        raise SystemExit(f"Inno Setup did not write {installer}")
    print(f"Built {installer}")


if __name__ == "__main__":
    main()
