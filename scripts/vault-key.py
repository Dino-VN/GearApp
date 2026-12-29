"""Writes native/common/vault_shares.inc for a release build, from GEARAPP_MODEL_KEY or .gearapp-keys.env.

Never print the key. Delete the written file after the build; git ignores it.
"""
import os
import pathlib
import secrets
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "native" / "common" / "vault_shares.inc"


def key() -> bytes:
    found = os.environ.get("GEARAPP_MODEL_KEY", "")
    file = ROOT / ".gearapp-keys.env"
    if not found and file.exists():
        for line in file.read_text(encoding="utf-8").splitlines():
            if line.startswith("GEARAPP_MODEL_KEY="):
                found = line.split("=", 1)[1]
    found = found.strip().strip("\"'")
    try:
        raw = bytes.fromhex(found)
    except ValueError:
        raw = b""
    if len(raw) != 32:
        sys.exit("vault-key: no GEARAPP_MODEL_KEY with 64 hex digits")
    return raw


def main() -> None:
    raw = key()
    slots = list(range(32))
    secrets.SystemRandom().shuffle(slots)
    a, b, add = (secrets.token_bytes(32) for _ in range(3))
    turns = [secrets.randbelow(7) + 1 for _ in range(32)]
    c = []
    for i, slot in enumerate(slots):
        v = ((raw[slot] ^ b[i]) + add[i]) & 255
        c.append(((v << turns[i] | v >> (8 - turns[i])) & 255) ^ a[i])
    names = {"SHARE_A": a, "SHARE_B": b, "SHARE_C": c, "TURNS": turns, "ADDS": add, "SLOTS": slots}
    OUT.write_text("".join(f"static const uint8_t {n}[32] = {{ {', '.join(map(str, v))} }};\n" for n, v in names.items()))
    print("vault-key: written")


main()
