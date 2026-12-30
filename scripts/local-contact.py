#!/usr/bin/env python3
"""Manage Keys' optional, device-only contact over an authorized adb connection."""
import argparse
import base64
import getpass
import json
import os
import re
import secrets
import subprocess
import sys
import time

URI = "content://uk.ccez.keys.control"
FIELDS = {
    "dial": "Country calling code (with +)",
    "phone": "National number (digits only)",
    "street": "Street address",
    "city": "City",
    "region": "Province or state",
    "postal": "Postal code",
    "country": "Country",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("set", "status", "clear"))
    args = parser.parse_args()
    serial = os.environ.get("KEYS_SERIAL")
    if not serial:
        parser.error("Set KEYS_SERIAL to the target device")
    adb = ["adb", "-s", serial]

    def status(clear=False):
        command = adb + ["shell", "content", "call", "--uri", URI, "--method", "local-contact"]
        if clear:
            command.extend(["--arg", "clear"])
        result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, check=True).stdout
        value = re.search(rb"out=([a-zA-Z0-9+/=]+)", result)
        if not value:
            sys.exit("Could not reach Keys local contact control")
        return base64.b64decode(value[1]).decode()

    if args.action == "clear":
        if status(clear=True) != "empty":
            sys.exit("Could not confirm removal")
        print("Cleared")
        return

    current = status()
    if args.action == "status":
        print("Configured" if re.fullmatch("[0-9a-f]{32}", current) else "Empty" if current == "empty" else "Unavailable")
        return

    # No values in argv, environment variables, terminal history or output.
    if sys.stdin.isatty():
        values = {k: getpass.getpass(prompt + "  ").strip() for k, prompt in FIELDS.items()}
    else:
        values = {k: sys.stdin.readline().strip() for k in FIELDS}
    if not all(values.values()):
        sys.exit("All fields are required")
    values["receipt"] = secrets.token_hex(16)
    payload = json.dumps(values, ensure_ascii=False).encode()
    if len(payload) > 4096:
        sys.exit("Contact exceeds the size limit")
    subprocess.run(adb + ["shell", "-T", "content", "write", "--uri", URI + "/local-contact"],
                   input=payload, capture_output=True, check=True, timeout=15)
    for _ in range(20):
        if status() == values["receipt"]:
            print("Saved and verified on device")
            return
        time.sleep(.2)
    sys.exit("Save unconfirmed. Check the calling code and number format.")


if __name__ == "__main__":
    main()
