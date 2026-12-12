"""Run the native follow transition with and without desktop motion."""
import time

from visual import ROOT, Session, Walk, mockup_fixture, stop


def sample(walk, reduced):
    name = "reduced" if reduced else "follow"
    if reduced:
        walk.session.env["PP_FIXTURE_REDUCED_MOTION"] = "1"
    walk.start(log=name)
    walk.node("Line 14 of 40")
    walk.click("Playback position", ("slider",), fx=68.4 / 242)
    walk.node("Line 13 of 40")
    # Exercise a seek within the current cue as well as a change of cue.
    walk.click("Playback position", ("slider",), fx=71.4 / 242)
    cue = walk.node("With the sun on our shoulders", ("button",))
    before = walk.rect(cue)
    walk.click("Play")
    walk.point(30, 30)
    positions = set()
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        box = walk.rect(cue)
        assert box.height == before.height, "Cue reflowed during playback"
        positions.add(box.y)
        time.sleep(.015)
    walk.click("Pause")
    walk.node("Line 14 of 40")
    walk.point(*walk.coordinates(walk.node("Playback position", ("slider",)), fx=.68))
    walk.screenshot(name)
    print("Cue positions", name, sorted(positions), flush=True)
    if reduced:
        assert len(positions) == 2
    else:
        assert len(positions) > 2
    stop(walk)


if __name__ == "__main__":
    session = Session("listening-cues")
    try:
        session.prepare()
        session.env.update(mockup_fixture(session.profile), PP_FIXTURE_SIZE="1280x800")
        walk = Walk(session, ROOT / "target/debug/examples/np_fixture")
        sample(walk, False)
        sample(walk, True)
    finally:
        session.close()
