#!/usr/bin/python3
"""Exercise live colour, font and transport settings through the visible controls."""

import json
import os
import time
from session import Session, ROOT

s = Session(os.environ.get("PP_PROOF_PROFILE", "full-library"))
try:
    palette = s.profile / "config/omarchy/current/theme/colors.toml"
    palette.parent.mkdir(parents=True, exist_ok=True)

    def accent(value):
        palette.write_text(
            f'accent = "{value}"\nbackground = "#101010"\nforeground = "#eeeeee"\n'
        )

    config = s.profile / "config/player"
    assert (config / "library.sqlite").is_file(), (
        "Run onboard.py in this proof profile first"
    )
    (config / "window.json").write_text(
        json.dumps(
            dict(
                width=1280,
                height=1460,
                maximised=False,
                x=None,
                y=None,
                sidebar_width=232,
                queue_width=320,
            )
        )
    )
    accent("#88553d")
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "appearance")
    s.find("Jump")
    s.press("Settings")
    s.press("Dark")
    s.find("Theme mode")
    time.sleep(0.5)
    s.press("Omarchy")
    log = s.profile / "appearance.log"

    def await_palette(seed):
        end = time.monotonic() + 60
        while time.monotonic() < end:
            if f'seed="{seed}"' in log.read_text():
                return
            time.sleep(0.15)
        raise RuntimeError(log.read_text()[-1200:])

    await_palette("#88553d")
    accent("#24786b")
    await_palette("#24786b")
    print("Omarchy palette changed in place from #88553d to #24786b", flush=True)
    saved_seed = json.loads((config / "theme.json").read_text())["seed"]
    s.press("Custom seed")
    await_palette(saved_seed)
    time.sleep(1)
    s.fill("Seed colour", "#6a8c96")
    time.sleep(0.4)
    s.press("Apply seed")
    end = time.monotonic() + 15
    while time.monotonic() < end:
        if json.loads((config / "theme.json").read_text())["seed"] == "#6a8c96":
            break
        time.sleep(0.1)
    else:
        s.capture(s.profile / "seed-error.png")
        raise RuntimeError([name for name, k, _ in s.nodes() if name])

    def choose(label, key, expected):
        for _ in range(3):
            s.press(label)
            time.sleep(0.6)
            if json.loads((config / "theme.json").read_text())[key] == expected:
                return
        raise RuntimeError(f"{key} did not persist {expected}")

    choose("Expressive", "palette", "expressive")
    choose("2025", "spec", "2025")
    choose("Very high", "contrast", "very-high")
    choose("Dominant", "nowPlaying", "dominant")
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (-10000.0, -10000.0))
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (670.0, 450.0))
    time.sleep(0.2)

    def lower_control(label):
        for _ in range(12):
            if any(
                name == label and node.get_action_iface() for name, _, node in s.nodes()
            ):
                s.press(label)
                return
            s.remote_call("NotifyPointerAxis", "(ddu)", (0.0, 200.0, 0))
            time.sleep(0.18)
        raise RuntimeError("Could not scroll to " + label)

    for label in [
        "Inter",
        "Bar",
        "Ignore background and surfaces",
        "Instant colour updates",
    ]:
        if label in ("Ignore background and surfaces", "Instant colour updates"):
            key = "ignoreSurfaces" if label.startswith("Ignore") else "instant"
            if json.loads((config / "theme.json").read_text())[key]:
                continue
        lower_control(label)
    time.sleep(0.6)
    config = s.profile / "config/player"
    settings = json.loads((config / "theme.json").read_text())
    expected = dict(
        mode="dark",
        source="custom",
        seed="#6a8c96",
        palette="expressive",
        spec="2025",
        contrast="very-high",
        nowPlaying="dominant",
        font="inter",
        ignoreSurfaces=True,
        instant=True,
    )
    assert all(settings[k] == v for k, v in expected.items()), settings
    assert json.loads((config / "prefs.json").read_text())["progressTransport"] == "bar"
    print("Persisted appearance", expected, "and transport progress=bar", flush=True)
finally:
    s.close()
