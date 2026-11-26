"""Private Mutter/AT-SPI and PipeWire services for the native proof."""

from contextlib import contextmanager
import os
import subprocess as sp
import time
from pathlib import Path
import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target/native-proof"
OUT = ROOT / "app-native/proof"


class Session:
    def __init__(self, name):
        runtime = Path(os.environ["XDG_RUNTIME_DIR"])
        assert os.environ.get("PP_HEADLESS") == "1" and runtime.name.startswith(
            "pp-headless-"
        )
        assert os.environ.get("WAYLAND_DISPLAY") == "pp-proof" and not os.environ.get(
            "DISPLAY"
        )
        assert name and name not in {".", ".."} and Path(name).name == name
        self.profile = WORK / name
        self.profile.mkdir(parents=True, exist_ok=True, mode=0o700)
        self.env = dict(
            os.environ,
            NO_AT_BRIDGE="0",
            PATINA_LOG="pp_app=info,patina_player_native=info",
            PIPEWIRE_RUNTIME_DIR=str(runtime),
            PULSE_SERVER="unix:" + str(runtime / "pulse/native"),
        )
        for key, sub in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_STATE_HOME", "state"),
        ]:
            self.env[key] = str(self.profile / sub)
            (self.profile / sub).mkdir(exist_ok=True)
        self.env["PATINA_CONFIG_DIR"] = str(self.profile / "config/player")
        self.processes = []
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)

    def start(self, args, name, **kwargs):
        with (self.profile / (name + ".log")).open("w") as log:
            proc = sp.Popen(args, env=self.env, stdout=log, stderr=sp.STDOUT, **kwargs)
        self.processes.append(proc)
        return proc

    def prepare(self):
        self.start(["pipewire"], "pipewire")
        time.sleep(0.6)
        # The policy-only WirePlumber profile never opens hardware devices.
        self.start(["wireplumber", "--profile", "policy"], "wireplumber")
        self.start(["pipewire-pulse"], "pulse")
        time.sleep(1)
        sp.run(
            [
                "pactl",
                "load-module",
                "module-null-sink",
                "sink_name=patina_native_proof",
            ],
            check=True,
            env=self.env,
            stdout=sp.DEVNULL,
        )
        sinks = sp.check_output(
            ["pactl", "list", "short", "sinks"], env=self.env, text=True
        )
        assert "patina_native_proof" in sinks and len(sinks.splitlines()) == 1, sinks
        key = self.start(
            ["/usr/libexec/oo7-daemon", "--login"], "keyring", stdin=sp.PIPE
        )
        key.stdin.write(b"native-proof-keyring\n")
        key.stdin.close()
        self.start(["/usr/libexec/at-spi-bus-launcher", "--launch-immediately"], "a11y")
        time.sleep(0.8)
        sp.run(
            [
                "gdbus",
                "call",
                "--session",
                "--dest",
                "org.a11y.Bus",
                "--object-path",
                "/org/a11y/bus",
                "--method",
                "org.freedesktop.DBus.Properties.Set",
                "org.a11y.Status",
                "IsEnabled",
                "<true>",
            ],
            check=True,
            stdout=sp.DEVNULL,
        )
        self.start(["/usr/libexec/at-spi2-registryd"], "registry")
        time.sleep(0.7)
        Atspi.init()
        name = "org.gnome.Mutter.RemoteDesktop"
        (self.remote,) = self.bus.call_sync(
            name,
            "/org/gnome/Mutter/RemoteDesktop",
            name,
            "CreateSession",
            None,
            None,
            0,
            5000,
            None,
        ).unpack()
        self.remote_call("Start")

    def remote_call(self, method, kind=None, args=()):
        name = "org.gnome.Mutter.RemoteDesktop"
        return self.bus.call_sync(
            name,
            self.remote,
            name + ".Session",
            method,
            GLib.Variant(kind, args) if kind else None,
            None,
            0,
            5000,
            None,
        )

    def key(self, sym, down):
        self.remote_call("NotifyKeyboardKeysym", "(ub)", (sym, down))

    def ctrl_k(self):
        # Mutter connects the emulated keyboard seat on its first key. Focus it
        # before sending the chord so the first press reaches the app.
        self.key(0xFFE1, True)
        self.key(0xFFE1, False)
        time.sleep(0.2)
        for code, down in [(29, True), (37, True), (37, False), (29, False)]:
            self.remote_call("NotifyKeyboardKeycode", "(ub)", (code, down))
            time.sleep(0.04)

    def type(self, text):
        for c in text:
            self.key(ord(c), True)
            self.key(ord(c), False)
        time.sleep(0.15)

    def chord(self, modifier, key):
        self.key(modifier, True)
        self.key(key, True)
        self.key(key, False)
        self.key(modifier, False)
        time.sleep(0.2)

    def nodes(self):
        pending = [Atspi.get_desktop(0)]
        while pending:
            n = pending.pop()
            try:
                if n is None:
                    continue
                yield n.get_name() or "", n.get_role_name(), n
                pending.extend(
                    reversed(
                        [n.get_child_at_index(i) for i in range(n.get_child_count())]
                    )
                )
            except GLib.Error:
                continue

    def find(self, name, role=None, timeout=8):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            for label, kind, node in self.nodes():
                if label == name and (role is None or role == kind):
                    return node
            time.sleep(0.1)
        raise RuntimeError(
            f"Missing {name!r} ({role}); tree: {[(a, b) for a, b, _ in self.nodes() if a][:100]}"
        )

    def press(self, name):
        end = time.monotonic() + 8
        while time.monotonic() < end:
            n = next(
                (
                    node
                    for label, _, node in self.nodes()
                    if label == name and node.get_action_iface()
                ),
                None,
            )
            if n:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError(
                f"No available action for {name}: {[(l, k) for l, k, _ in self.nodes() if l][:100]}"
            )
        assert n.get_action_iface().do_action(0), name
        time.sleep(0.2)

    def fill(self, name, text):
        n = next(
            (
                n
                for label, _, n in self.nodes()
                if label == name and n.get_role_name() not in ("label", "static")
            ),
            None,
        )
        if not n:
            print("Fields:", [(a, b) for a, b, _ in self.nodes() if a], flush=True)
        assert n and n.get_component_iface().grab_focus(), name
        self.key(0xFFE1, True)
        self.key(0xFFE1, False)
        time.sleep(0.15)
        self.chord(0xFFE3, ord("a"))
        self.type(text)

    def close(self):
        for proc in reversed(self.processes):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(4)
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait()

    @contextmanager
    def window_stream(self):
        """Capture the focused app with Mutter's PipeWire stream on this private bus."""
        name = "org.gnome.Mutter.ScreenCast"

        def call(path, iface, method, args=None):
            return self.bus.call_sync(
                name, path, iface, method, args, None, 0, 5000, None
            ).unpack()

        (path,) = call(
            "/org/gnome/Mutter/ScreenCast",
            name,
            "CreateSession",
            GLib.Variant("(a{sv})", ({},)),
        )
        try:
            (stream,) = call(
                path, name + ".Session", "RecordWindow", GLib.Variant("(a{sv})", ({},))
            )
            node = []
            signal = self.bus.signal_subscribe(
                name,
                name + ".Stream",
                "PipeWireStreamAdded",
                stream,
                None,
                0,
                lambda bus, sender, obj, iface, method, args: node.extend(
                    args.unpack()
                ),
            )
            call(path, name + ".Session", "Start")
            end = time.monotonic() + 8
            while not node and time.monotonic() < end:
                GLib.MainContext.default().iteration(False)
                time.sleep(0.01)
            self.bus.signal_unsubscribe(signal)
            assert node, "No PipeWire screen capture node"
            yield node[0]
        finally:
            call(path, name + ".Session", "Stop")

    def capture(self, destination):
        with self.window_stream() as node:
            sp.run(
                [
                    "gst-launch-1.0",
                    "-q",
                    "pipewiresrc",
                    "path=" + str(node),
                    "num-buffers=1",
                    "!",
                    "videoconvert",
                    "!",
                    "pngenc",
                    "!",
                    "filesink",
                    "location=" + str(destination),
                ],
                env=self.env,
                check=True,
                timeout=12,
            )
