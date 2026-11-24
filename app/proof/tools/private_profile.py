"""Keep proof launchers and their subprocesses in private profile directories."""
import os
from pathlib import Path
import socket
import stat


def require_headless():
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    if (os.environ.get("PP_HEADLESS") != "1"
        or runtime.parent != Path("/tmp")
        or not runtime.name.startswith("pp-headless-")
        or runtime != runtime.resolve()
        or os.environ.get("WAYLAND_DISPLAY") != "pp-proof"
        or not (runtime / "pp-proof").is_socket()
        or not os.environ.get("DBUS_SESSION_BUS_ADDRESS")):
        raise RuntimeError("Run proof tools through app/proof/tools/headless.sh")


def profile_environment(profile):
    """Check a scratch profile before letting WebKit or a keyring use it."""
    require_headless()
    profile = Path(profile)
    if (profile.parent != Path("/tmp") or not profile.name.startswith("pp-")
        or profile != profile.resolve()):
        raise RuntimeError(f"Expected a private proof profile under /tmp: {profile}")
    mode = profile.stat()
    if not stat.S_ISDIR(mode.st_mode) or mode.st_uid != os.getuid() or mode.st_mode & 0o077:
        raise RuntimeError(f"Expected an owner-only proof profile: {profile}")
    env = dict(os.environ)
    for key, subdir in (("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache"),
                        ("XDG_CONFIG_HOME", "config"), ("XDG_STATE_HOME", "state"),
                        ("PATINA_CONFIG_DIR", "settings")):
        path = profile / subdir
        if path.is_symlink():
            raise RuntimeError(f"Proof profile directory must be local: {path}")
        path.mkdir(mode=0o700, exist_ok=True)
        env[key] = str(path)
    return env


def webdriver_ports():
    """Choose two loopback ports, refusing an explicitly configured port already in use."""
    with socket.socket() as driver, socket.socket() as native:
        driver.bind(("127.0.0.1", int(os.environ.get("PP_WEBDRIVER_PORT", "0"))))
        native.bind(("127.0.0.1", int(os.environ.get("PP_WEBDRIVER_NATIVE_PORT", "0"))))
        return str(driver.getsockname()[1]), str(native.getsockname()[1])
