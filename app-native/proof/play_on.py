"""Isolated native Play on walk using the real Snapcast backend and a loopback fixture."""

import json
import socketserver
import threading

from interactions import BUTTON_ROLES, ENTER, ESC, MPRIS_NAME, MPRIS_PATH, MPRIS_PLAYER, TAB, until
from session import GLib


class Server(socketserver.ThreadingTCPServer):
    daemon_threads = True


class Control(socketserver.StreamRequestHandler):
    def handle(self):
        request = json.loads(self.rfile.readline())
        fixture = self.server.fixture
        if request["method"] == "Server.GetStatus":
            result = {"server": {
                "streams": [{"id": "Patina", "status": "playing"}],
                "groups": [{"id": "proof", "stream_id": "Patina", "clients": [{
                    "id": "proof-client", "connected": True,
                    "config": {"volume": fixture.volume},
                }]}],
            }}
        else:
            assert request["method"] == "Client.SetVolume", request["method"]
            fixture.volume = request["params"]["volume"]
            result = {"volume": fixture.volume}
        self.wfile.write(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}).encode() + b"\n")


class Audio(socketserver.BaseRequestHandler):
    def handle(self):
        while block := self.request.recv(65536):
            if any(block):
                self.server.fixture.audio_bytes += len(block)


class Receiver:
    def __init__(self, env, settings=False):
        self.volume = {"percent": 100, "muted": False}
        self.audio_bytes = 0
        self.control = Server(("127.0.0.1", 0), Control)
        self.source = Server(("127.0.0.1", 0), Audio)
        for service in (self.control, self.source):
            service.fixture = self
            threading.Thread(target=service.serve_forever, daemon=True).start()
        env["PATINA_SNAPCAST_SERVER"] = f"127.0.0.1:{self.control.server_address[1]}"
        env["PATINA_SNAPCAST_SOURCE"] = f"127.0.0.1:{self.source.server_address[1]}"
        env["PATINA_SNAPCAST_STREAM"] = "Patina"
        if not settings:
            env["PP_PLAY_ON_FIXTURES"] = "1"
        self.available = True

    def lose_control(self):
        if self.available:
            self.control.shutdown()
            self.control.server_close()
            self.available = False

    def close(self):
        self.lose_control()
        self.source.shutdown()
        self.source.server_close()


def exercise(w, receiver):
    def active(label):
        return label == "Playing on Proof receiver"

    def snapcast(label):
        return label.startswith("Proof receiver, Snapcast · Multiroom")

    local = "This computer, Local output"

    def position():
        return w.mpris("Position") / 1_000_000

    w.playback(True)
    local_volume = w.mpris("Volume")
    w.click("Play on")
    w.node(local)
    w.checked(local, True)
    w.node(snapcast)
    w.node("Living Room TV, Google Cast · TV")
    w.node("Downstairs, Google Cast · Speaker group")
    w.screenshot("play-on-transport")
    w.click("Living Room TV, Google Cast · TV")
    w.node("Living Room TV, Couldn’t connect")
    w.checked(local, True)
    w.screenshot("play-on-error")
    w.key(ESC)
    w.absent(local)
    w.key(ENTER)
    w.node(local)
    w.key(TAB)
    w.key(ENTER)
    w.node(active, BUTTON_ROLES)
    until(lambda: receiver.audio_bytes > 38400, "The receiver did not get post-DSP PCM")
    assert w.mpris("PlaybackStatus") == "Playing"
    w.click("Volume", ("slider",), fx=0.58)
    until(lambda: 45 <= receiver.volume["percent"] <= 70, "The transport slider did not reach Snapcast")
    print("Transport volume slider reached Snapcast JSON-RPC", flush=True)
    print("Play on transport: keyboard open, Escape focus return, Tab and Enter select receiver", flush=True)

    w.player_method("Pause")
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "MPRIS pause did not reach the remote route")
    paused = position()
    w.session.bus.call_sync(
        MPRIS_NAME, MPRIS_PATH, MPRIS_PLAYER, "Seek",
        GLib.Variant("(x)", (5_000_000,)), None, 0, 3000, None,
    )
    until(lambda: abs(position() - paused - 5.0) < 1.0, "MPRIS seek did not reach the remote route")
    w.session.bus.call_sync(
        MPRIS_NAME, MPRIS_PATH, "org.freedesktop.DBus.Properties", "Set",
        GLib.Variant("(ssv)", (MPRIS_PLAYER, "Volume", GLib.Variant("d", 0.35))),
        None, 0, 3000, None,
    )
    until(lambda: receiver.volume["percent"] == 35, "MPRIS volume did not reach Snapcast JSON-RPC")
    w.player_method("Play")
    until(lambda: w.mpris("PlaybackStatus") == "Playing", "Remote playback did not resume")
    previous = receiver.audio_bytes
    until(lambda: receiver.audio_bytes > previous + 19200, "PCM did not resume after MPRIS Play")
    w.player_method("Next")
    w.playing("Continuous Sine Part 1")
    print("MPRIS on Snapcast: pause, seek, volume, play and next passed", flush=True)

    w.click("Open Now Playing")
    w.node("Back to library")
    if w.lookup("Hide lyrics", BUTTON_ROLES):
        w.click("Hide lyrics", BUTTON_ROLES)
    w.click("Volume", ("slider",), fx=0.75)
    until(lambda: 60 <= receiver.volume["percent"] <= 85, "The Now Playing slider did not reach Snapcast")
    print("Now Playing volume slider reached Snapcast JSON-RPC", flush=True)
    w.node(active, BUTTON_ROLES)
    w.click(active, BUTTON_ROLES)
    w.checked(snapcast, True)
    w.screenshot("play-on-now-playing")
    before_stop = position()
    w.key(ESC)
    trigger = w.rect(w.node(active, BUTTON_ROLES))
    stop = w.rect(w.node("Stop casting", BUTTON_ROLES))
    assert trigger.x + trigger.width <= stop.x, "Now Playing casting controls overlap"
    w.screenshot("play-on-active")
    w.click("Stop casting", BUTTON_ROLES)
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "Now Playing Stop casting resumed local playback")
    assert abs(position() - before_stop) < 1.0, "Now Playing Stop casting changed position"
    assert abs(w.mpris("Volume") - local_volume) < 0.001, "Local output volume was not restored"
    print("Now Playing Stop casting preserved position and paused locally", flush=True)

    w.click("Back to library")
    w.playback(True)
    w.click("Play on", BUTTON_ROLES)
    w.click(snapcast, BUTTON_ROLES)
    w.node(active, BUTTON_ROLES)
    w.click(active, BUTTON_ROLES)
    stop = w.node("Stop casting", BUTTON_ROLES)
    assert stop.get_action_iface().do_action(0)
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "Popover Stop casting resumed local playback")
    print("Play on popover Stop casting paused local playback", flush=True)

    w.playback(True)
    w.click("Play on", BUTTON_ROLES)
    w.click(snapcast, BUTTON_ROLES)
    w.node(active, BUTTON_ROLES)
    receiver.lose_control()
    w.node("Play on", BUTTON_ROLES)
    until(lambda: w.mpris("PlaybackStatus") == "Playing", "Receiver loss did not return to local playback")
    print("Snapcast receiver loss returned to This computer during playback", flush=True)


def exercise_settings(w, receiver):
    def open_casting(trigger):
        w.click(trigger)
        w.node(lambda label: label.startswith("Proof receiver, Snapcast · Multiroom"), BUTTON_ROLES)
        action = w.node("Casting settings", BUTTON_ROLES).get_action_iface()
        assert action.do_action(0)
        w.node("Patina with lyrics", BUTTON_ROLES)

    open_casting("Play on")
    w.checked("Patina", True)
    w.node("Using Google standard for this music server. The Patina screen requires HTTPS.")
    w.node("Patina with lyrics")
    w.node("Google standard")
    w.node("Set default output, Proof receiver", BUTTON_ROLES)
    w.screenshot("casting-settings")
    w.point(660, 611)
    w.input("wheel 160")
    w.node("Save Snapcast settings", BUTTON_ROLES)
    w.click("44.1 kHz")
    w.checked("44.1 kHz", True)
    w.click("Save Snapcast settings")
    w.screenshot("casting-snapcast")
    w.input("wheel -160")
    w.click("Patina with lyrics")
    w.checked("Patina with lyrics", True)
    w.click("Set default output, Proof receiver", BUTTON_ROLES)
    w.checked("Default output, Proof receiver", True)
    w.screenshot("casting-default")
    w.app.terminate()
    w.app.wait(15)
    w.start()
    w.node(lambda name: name in ("Connected to Proof receiver", "Playing on Proof receiver"), BUTTON_ROLES)
    previous = receiver.audio_bytes
    w.playback(True)
    until(lambda: receiver.audio_bytes > previous + 38400, "The saved output did not receive audio after restart")
    w.node("Playing on Proof receiver", BUTTON_ROLES)
    print("Casting settings: saved default routed PCM to the same receiver on next launch", flush=True)
    w.screenshot("casting-default-restarted")
    open_casting("Playing on Proof receiver")
    w.checked("Patina with lyrics", True)
    w.node("Using Google standard for this music server. The Patina screen requires HTTPS.")
    print("Casting settings: HTTP library shows Google standard while preserving the Patina preference", flush=True)
    w.screenshot("casting-stability-settings")
    w.click("Stop casting", BUTTON_ROLES)
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "Settings Stop casting resumed local playback")
    print("Casting settings Stop casting paused locally", flush=True)
    w.click("This computer by default")
