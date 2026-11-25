#!/usr/bin/python3
"""Exercise search modifiers, keyboard selection, pointer drags and read failures."""

import os
import re
import time
from contextlib import contextmanager

from run import (
    ARTIST,
    TRACK,
    ROOT,
    Session,
    capture,
    filter_and_press,
    fixture,
    go,
    one,
    queue_checkpoint,
    selection,
    settled,
    window,
)


def keys(session, *codes):
    for code in codes:
        session.remote_call("NotifyKeyboardKeycode", "(ub)", (code, True))
    for code in reversed(codes):
        session.remote_call("NotifyKeyboardKeycode", "(ub)", (code, False))
    time.sleep(0.18)


def jump(session, query):
    session.ctrl_k()
    session.find("Jump search")
    session.type(query)
    session.find("Top hit")


class Pointer:
    def __init__(self, session, path):
        self.session = session
        self.log = path.open()
        self.log.seek(0, 2)
        self.position = None
        self.move(-10000, -10000)
        for y in range(12):
            for _ in range(14):
                if self.move(140 if y % 2 == 0 else -140, 0):
                    return
            if self.move(0, 96):
                return
        raise RuntimeError("Could not target the native Wayland surface")

    def move(self, dx, dy):
        self.session.remote_call(
            "NotifyPointerMotionRelative", "(dd)", (float(dx), float(dy))
        )
        time.sleep(0.045)
        for line in self.log:
            if re.search(r"wl_pointer#\d+\.leave\(", line):
                self.position = None
            m = re.search(
                r"wl_pointer#\d+\.(?:enter\(\d+, wl_surface#\d+, |motion\(\d+, )([\d.]+), ([\d.]+)\)",
                line,
            )
            if m:
                self.position = tuple(map(float, m.groups()))
        return self.position

    def point(self, x, y):
        assert self.position
        self.move(x - self.position[0], y - self.position[1])
        assert (
            self.position
            and abs(self.position[0] - x) < 5
            and abs(self.position[1] - y) < 5
        ), (self.position, x, y)

    def button(self, down, code=272):
        self.session.remote_call("NotifyPointerButton", "(ib)", (code, down))
        time.sleep(0.07)

    def click(self, x, y, code=272):
        self.point(x, y)
        self.button(True, code)
        self.button(False, code)

    def drag(self, start, end):
        self.point(*start)
        self.button(True)
        dx, dy = ((stop - begin) / 9 for begin, stop in zip(start, end))
        for _ in range(9):
            self.move(dx, dy)
        self.button(False)
        time.sleep(0.28)

    def close(self):
        self.log.close()


def row_at(session, prefix, region):
    def matching(name, role):
        return role == "list item" and name.startswith(prefix)

    for name, role, node in session.nodes():
        if matching(name, role):
            rect = node.get_component_iface().get_extents(1)
            x = rect.x + rect.width / 2
            y = rect.y + rect.height / 2
            if region(x, y) and y >= 46 and y < 728:
                return x, y
    raise RuntimeError(f"No visible row {prefix!r} in the expected region")


def queue_titles(session):
    names = []
    for name, role, n in session.nodes():
        if role == "list item" and name.startswith("Continuous Sine Part "):
            r = n.get_component_iface().get_extents(1)
            if r.x >= 960:
                names.append(name.split(" · ")[0])
    return names


def waits_until(predicate, name):
    end = time.monotonic() + 10
    while time.monotonic() < end:
        if predicate():
            return
        time.sleep(0.09)
    raise RuntimeError(name)


@contextmanager
def unreadable_mirror(profile):
    # The profile lives in this run's target/native-proof directory. Move the
    # database out of the normal lookup path and restore each file on exit.
    files = []
    try:
        for suffix in ("", "-wal", "-shm"):
            path = profile / ("library.sqlite" + suffix)
            backup = path.with_name(path.name + ".browse-proof-backup")
            if path.exists():
                assert not backup.exists(), backup
                path.rename(backup)
                files.append((path, backup))
        yield
    finally:
        for path, backup in reversed(files):
            backup.rename(path)


def main():
    s = Session(os.environ.get("PP_BROWSE_PROFILE", "n5-browse"))
    profile = s.profile / "config/player"
    out = ROOT / "target/native-proof/n5-browse-results/screens"
    try:
        s.prepare()
        ids = fixture(s, profile)
        queue_checkpoint(profile, ids)
        p = window(s, 1280, 800, diagnostic=True)
        s.find("Jump")
        settled(s, 1280)
        fixture(s, profile)
        go(s, "Albums")
        loaded = one(
            s, lambda n, _: n.startswith("8,00") and n.endswith("albums"), "album count"
        )
        assert loaded
        filter_input = s.find("Filter albums", "entry")
        assert filter_input.get_component_iface().grab_focus()
        jump(s, "Proof")
        previous = selection(s)
        keys(s, 15)
        assert previous != selection(s), "Tab did not select a different Jump group"
        capture(s, out / "jump-tab-focus.png", 1280, 800)
        keys(s, 1)
        from gi.repository import Atspi

        waits_until(
            lambda: filter_input.get_state_set().contains(Atspi.StateType.FOCUSED),
            "Jump did not restore filter focus",
        )

        jump(s, "Continuous Sine Part 3")
        keys(s, 28)
        s.find("The Sine Suite", "label")
        one(
            s,
            lambda n, r: n.startswith("Continuous Sine Part 3") and r == "list item",
            "Jump track in album",
        )
        assert any(n.startswith("Continuous Sine Part 3") for n in selection(s)), (
            selection(s)
        )
        s.ctrl_k()
        s.find("Recent")
        keys(s, 1)
        print("Jump Tab, Enter to a track, recents and Escape focus return", flush=True)

        go(s, "Tracks")
        one(
            s,
            lambda n, _: n.startswith("100,00") and n.endswith("tracks"),
            "track count",
        )
        pointer = Pointer(s, s.profile / "browse-1280.log")
        row_x, row_y = row_at(s, "Continuous Sine Part 1", lambda x, _: x < 950)
        pointer.click(row_x, row_y)
        keys(s, 42, 108)
        s.find("2 selected")
        capture(s, out / "tracks-keyboard-selection.png", 1280, 800)
        keys(s, 107)
        one(
            s,
            lambda n, r: n == "100,007" and r == "label",
            "End reached final virtual row",
        )
        print("Track range selection and End navigation", flush=True)

        keys(s, 29, 16)
        s.find("Now playing")
        s.find("Next up")
        first = row_at(s, "Continuous Sine Part 2", lambda x, _: x > 960)
        second = row_at(s, "Continuous Sine Part 3", lambda x, _: x > 960)
        failures = []
        pointer.drag(first, (second[0], second[1] + 12))
        try:
            waits_until(
                lambda: (
                    queue_titles(s)[-2:]
                    == ["Continuous Sine Part 3", "Continuous Sine Part 2"]
                ),
                "queue drag did not reorder",
            )
            print("Queue pointer reorder changed the next-up order", flush=True)
        except RuntimeError as e:
            print(e, flush=True)
            failures.append(str(e))
            queue_focus = s.find("Queue tracks")
            assert queue_focus.get_component_iface().grab_focus()
            keys(s, 56, 108)
            waits_until(
                lambda: (
                    queue_titles(s)[-2:]
                    == ["Continuous Sine Part 3", "Continuous Sine Part 2"]
                ),
                "keyboard queue reorder did not change the order",
            )
            print("Queue Alt+Down reordered the next-up rows", flush=True)
        s.fill("Filter tracks", "Continuous Sine Part 3")
        one(s, lambda n, r: n == "1 track" and r == "label", "track text filter")
        source = row_at(s, "Continuous Sine Part 3", lambda x, _: x < 950)
        destination = row_at(s, "Continuous Sine Part 2", lambda x, _: x > 960)
        pointer.drag(source, (destination[0], destination[1] + 56))
        try:
            waits_until(
                lambda: queue_titles(s).count("Continuous Sine Part 3") == 2,
                "track drag did not add to queue",
            )
            print("Dragged a filtered track across to the queue", flush=True)
        except RuntimeError as e:
            print(e, flush=True)
            failures.append(str(e))
        pointer.close()

        for query, modifier in [
            ("Continuous Sine Part 2", 29),
            ("Continuous Sine Part 3", 56),
        ]:
            before = len(queue_titles(s))
            jump(s, query)
            keys(s, modifier, 28)
            waits_until(
                lambda: len(queue_titles(s)) == before + 1,
                f"Jump modifier {modifier} did not queue",
            )
        jump(s, "Continuous Sine Part 2")
        keys(s, 42, 28)
        waits_until(
            lambda: queue_titles(s)[:1] == ["Continuous Sine Part 2"],
            "Shift+Enter did not play the hit",
        )
        s.press("Clear queue")
        s.find("The queue is empty")
        capture(s, out / "queue-empty.png", 1280, 800)
        s.press("Close queue")
        print("Jump Shift/Ctrl/Alt+Enter and queue clear", flush=True)

        go(s, "Artists")
        filter_and_press(s, "Filter artists", "Proof", ARTIST)
        s.find("Artist information")
        one(
            s,
            lambda n, r: n.startswith(TRACK) and r == "list item",
            "artist tracks loaded",
        )
        s.press("Artist information")
        s.find("About this artist")
        capture(s, out / "artist-information.png", 1280, 800)
        keys(s, 1)

        for page, label in (
            ("Albums", "albums"),
            ("Artists", "artists"),
            ("Album artists", "album artists"),
            ("Genres", "genres"),
            ("Playlists", "playlists"),
            ("Tracks", "tracks"),
        ):
            go(s, page)
            s.fill("Filter " + label, "patina nonmatching proof text")
            s.find("No " + label + " match", timeout=60)
            capture(
                s, out / (page.lower().replace(" ", "-") + "-no-match.png"), 1280, 800
            )
        print("Catalogue and track no-match states", flush=True)

        with unreadable_mirror(profile):
            go(s, "Albums")
            s.find("Could not read the local library.")
            s.find("Try again")
            capture(s, out / "albums-read-error.png", 1280, 800)
        s.press("Try again")
        one(
            s,
            lambda n, _: n.startswith("8,00") and n.endswith("albums"),
            "albums recovered after retry",
        )
        print("Mirrored-library read error and recovery", flush=True)
        s.press("close")
        p.wait(15)
        if failures:
            raise RuntimeError("; ".join(failures))
    finally:
        s.close()


if __name__ == "__main__":
    main()
