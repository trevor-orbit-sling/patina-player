"""Check the Next up preview and the local diagnostics window against dev Navidrome."""
import re
import time

from interactions import Atspi, DOWN, ESC, TAB, TRACK, until


def exercise(w):
    server = lambda name: name.startswith("127.0.0.1") and " · " in name
    preview = lambda name: name.startswith("Next up · " + TRACK + "1 · ")
    w.click("Open Now Playing")
    w.node(preview, ("button",))
    w.screenshot("next-up")
    w.click(preview)
    w.playing(TRACK + "1")
    w.playback(False)
    w.click("Back to library")
    print("PASS Next up preview plays its displayed track", flush=True)

    w.click(server, ("button",))
    w.click("Server settings")
    w.click("Sync library")
    w.click(server, ("button",))
    request_label = re.compile(r"^(Just now|\d+s ago) · [\w ]+ · (OK|Error) · \d+ ms$")
    w.node(lambda label: bool(request_label.match(label)), ("list item",))
    summary = re.compile(r"^[1-9]\d* requests? · \d+ errors? · avg \d+ ms$")
    w.node(lambda label: bool(summary.match(label)))
    w.screenshot("server-recent-activity")

    def list_focused():
        node = w.node("Recent server requests, last 30 seconds")
        return node.get_state_set().contains(Atspi.StateType.FOCUSED)

    for _ in range(12):
        if list_focused():
            break
        w.key(TAB)
    assert list_focused(), "Tab did not reach the request history"
    w.key(DOWN)
    w.node("0 requests · 0 errors · avg 0 ms", timeout=95)
    w.node("No requests in the last 30 seconds")
    w.key(ESC)
    w.absent("Close server switcher")
    w.click(server, ("button",))
    time.sleep(1.2)  # Observe a fresh timer tick after reopening.
    w.node("0 requests · 0 errors · avg 0 ms")
    w.node("No requests in the last 30 seconds")
    w.key(ESC)
    w.absent("Close server switcher")
    print("PASS server activity shows requests, receives keyboard focus, expires live and reopens idle", flush=True)
