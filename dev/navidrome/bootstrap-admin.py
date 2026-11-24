#!/usr/bin/env python3
"""Create the fixed local admin on a fresh Navidrome database, then verify it."""
import hashlib
import json
import urllib.error
import urllib.parse
import urllib.request

BASE = "http://127.0.0.1:4533"
USER = "admin"
PASSWORD = "patina-dev-only"
SALT = "patinadev"
VERSION = "1.16.1"

payload = json.dumps({"username": USER, "password": PASSWORD}).encode()
request = urllib.request.Request(
    f"{BASE}/auth/createAdmin", data=payload, headers={"Content-Type": "application/json"}
)
try:
    with urllib.request.urlopen(request, timeout=30) as response:
        result = json.load(response)
        if result.get("username") != USER or result.get("isAdmin") is not True:
            raise RuntimeError(f"Unexpected admin bootstrap response: {result}")
except urllib.error.HTTPError as error:
    if error.code != 403:  # existing user database; validate the fixed credentials below
        raise

token = hashlib.md5((PASSWORD + SALT).encode()).hexdigest()
query = urllib.parse.urlencode(
    {"u": USER, "t": token, "s": SALT, "v": VERSION, "c": "patina-player-dev", "f": "json"}
)
with urllib.request.urlopen(f"{BASE}/rest/ping.view?{query}", timeout=15) as response:
    ping = json.load(response)["subsonic-response"]
if ping.get("status") != "ok":
    raise RuntimeError(f"The local admin password does not authenticate: {ping}")
print("Navidrome admin credentials verified (admin / patina-dev-only, local development only)")
