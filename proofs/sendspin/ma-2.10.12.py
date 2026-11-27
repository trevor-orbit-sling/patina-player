"""Drive the same Music Assistant setup and Browse commands as its frontend."""

import json
import secrets
import time
from importlib.metadata import version
from pathlib import Path
from urllib.request import Request, urlopen

from aiosendspin.models.core import ClientHelloPayload

BASE = "http://127.0.0.1:8095"
SOURCE = "Patina Player"
SPEAKER = "Patina Reference Player"


def request(path, body=None, token=None):
    headers = {"Accept-Language": "en"}
    if body is not None:
        headers["Content-Type"] = "application/json"
    if token:
        headers["Authorization"] = f"Bearer {token}"
    with urlopen(
        Request(BASE + path, None if body is None else json.dumps(body).encode(), headers),
        timeout=15,
    ) as response:
        return json.load(response)


def until(fn, message):
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline:
        if result := fn():
            return result
        time.sleep(0.2)
    raise AssertionError(message)


def verify_role_negotiation():
    legacy = {"name": SOURCE, "supported_roles": ["source@v1"],
              "supported_pair_methods": {"pairing_psk": {"locations": ["operator"]}},
              "unpaired_access": {"enabled": True}}
    assert ClientHelloPayload.from_dict(legacy).activatable_roles == []
    legacy["source@v1_support"] = {"features": {"line_sense": True}}
    assert ClientHelloPayload.from_dict(legacy).activatable_roles == ["source@v1"]
    print("Pinned server parser: old hello drops source@v1; support object preserves it")


def main():
    assert version("aiosendspin") == "10.2.1"
    verify_role_negotiation()
    info = request("/info")
    assert (info["server_version"], info["schema_version"]) == ("2.10.12", 65), info
    print(f'Music Assistant {info["server_version"]} (schema {info["schema_version"]}), aiosendspin {version("aiosendspin")}')
    token = request("/setup", {
        "username": "proof", "password": secrets.token_urlsafe(),
    })["token"]

    def api(command, **args):
        return request("/api", {"command": command, "args": args}, token)

    def player(name):
        return next((p for p in api("players/all") if p["name"] == name), None)

    api("config/onboard_complete")
    source = until(lambda: player(SOURCE), "Patina was never registered")
    assert source["type"] == "source", source["type"]
    assert source["needs_setup"], "Fresh Patina identity should require pairing"
    print("Patina registered as type SOURCE before pairing")

    speaker = until(lambda: player(SPEAKER), "Reference player never connected")
    if speaker["needs_setup"]:
        step = api("config/players/setup", player_id=speaker["player_id"])
        step = api("config/flows/submit", flow_id=step["flow_id"],
                   values={"connect_method": "unpaired"})
        assert step["type"] == "finish", (step.get("type"), step.get("step_id"))
    speaker = until(lambda: (p if (p := player(SPEAKER)) and not p["needs_setup"] else None),
                    "Reference player did not finish setup")

    def browse_source():
        return next((item for item in api("music/browse", player_id=speaker["player_id"])
                     if item.get("item_id") == source["player_id"]), None)

    assert not browse_source(), "Unpaired Patina appeared in Browse"
    step = api("config/players/setup", player_id=source["player_id"])
    assert step["step_id"] == "approve_device_source", step.get("step_id")
    print("MA Start setup offered the audio-input consent screen")
    step = api("config/flows/submit", flow_id=step["flow_id"], values={"connect_method": "pair"})
    assert step["step_id"] == "enter_token", step.get("step_id")
    code_file = Path("/proof/exchange/code")
    code = until(lambda: code_file.read_text() if code_file.exists() else None,
                 "Patina did not produce a code")
    step = api("config/flows/submit", flow_id=step["flow_id"], values={"pairing_token": code})
    if step["type"] == "progress":
        flow_id = step["flow_id"]

        def completed():
            next_step = api("config/flows/get", flow_id=flow_id)
            return next_step if next_step["type"] != "progress" else None

        step = until(completed, "MA did not finish pairing")
    assert step["type"] == "finish", (step.get("type"), step.get("step_id"), step.get("errors"))
    until(lambda: not player(SOURCE)["needs_setup"], "Patina still requires setup after pairing")
    live_input = until(browse_source, "Patina did not appear in Browse after pairing")
    assert live_input["name"] == f"Sendspin Source ({SOURCE})", live_input["name"]
    assert live_input["provider_mappings"][0]["provider_domain"] == "sendspin_source"
    print(f'Paired input in the speaker’s Browse results: {live_input["name"]}')

    # Browse's Play action passes the source URI as media to the selected player.
    api("player_queues/play_media", queue_id=speaker["player_id"], media=live_input["uri"])
    until(lambda: player(SPEAKER)["playback_state"] == "playing",
          "Music Assistant did not start playback on the reference speaker")
    print("Browse → Sendspin Source (Patina Player) → Play started playback on the separate reference player")


if __name__ == "__main__":
    main()
