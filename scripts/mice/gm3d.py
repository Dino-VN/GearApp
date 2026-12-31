"""Write a marked GM3D v1 mesh for GearApp. No intermediate model files."""

import os
import re
import struct
import zlib
from pathlib import Path

import numpy as np
from blake3 import blake3
from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_encrypt
from nacl.signing import SigningKey

ROOT = Path(__file__).resolve().parents[2]


def publisher(path):
    keys = {}
    for line in path.read_text().splitlines():
        name, _, value = line.partition("=")
        if name in {"GEARAPP_MODEL_KEY", "GEARAPP_MODEL_SIGN_KEY", "GEARAPP_MODEL_PUBKEY"}:
            value = value.strip().strip("\"'")
            if not re.fullmatch("[0-9a-fA-F]{64}", value):
                raise SystemExit(f"Invalid {name}")
            keys[name] = bytes.fromhex(value)
    if len(keys) != 3:
        raise SystemExit("Missing GM3D keys")
    signer = SigningKey(keys["GEARAPP_MODEL_SIGN_KEY"])
    vault = (ROOT / "src/models/vault.blood").read_text()
    public = bytes(signer.verify_key)
    if public != keys["GEARAPP_MODEL_PUBKEY"] or f'GM3D_PUBLISHER: str = "{public.hex()}"' not in vault:
        raise SystemExit("GM3D publisher mismatch")
    return keys["GEARAPP_MODEL_KEY"], signer


def envelope(slug, payload, master, signer):
    name = slug.encode("ascii")
    key_id = b"\x01"
    nonce = os.urandom(24)
    header = b"GM3D\x01" + key_id + nonce
    aad = b"GM3D:v1:" + key_id + b":" + name
    key = blake3(master + key_id + name, derive_key_context="GearApp GM3D v1").digest()
    sealed = crypto_aead_xchacha20poly1305_ietf_encrypt(payload, aad, nonce, key)
    signature = signer.sign(header + name + sealed).signature
    return header + signature + sealed


def octahedral(normals):
    n = normals / np.abs(normals).sum(axis=1, keepdims=True)
    xy = n[:, :2]
    folded = (1 - np.abs(xy[:, ::-1])) * np.where(xy < 0, -1, 1)
    return np.rint(127 * np.where(n[:, 2:] < 0, folded, xy)).astype('i1')


def indices(triangles):
    data = bytearray()
    for d in np.diff(triangles.ravel(), prepend=0).tolist():
        value = 2*d if d >= 0 else -2*d - 1
        while value >= 128:
            data.append(128 | (value & 127))
            value >>= 7
        data.append(value)
    return data


def publish(slug, mesh, keys):
    points, normals, labels, faces = mesh
    if not (0 < len(points) <= 65535 and 0 < len(faces) <= 120000):
        raise ValueError(f"{len(points)} points, {len(faces)} faces")
    if not np.isfinite(points).all() or not np.all(np.linalg.norm(normals, axis=1) > 1e-8):
        raise ValueError("Invalid surface")
    # Only decals use the common reference box. The camera sees real millimeters.
    half = np.ptp(points, axis=0) / 2
    points = points - (points.min(axis=0) + half)
    header = struct.pack("<II6f", len(points), len(faces), *-half, *half)
    packed = np.empty(len(points), dtype=[("xyz", "<i2", 3), ("n", "i1", 2), ("part", "u1")])
    packed["xyz"] = np.rint(points * 32767 / half)
    packed["n"] = octahedral(normals)
    packed["part"] = labels
    raw = header + packed.tobytes() + indices(faces)
    data = envelope(slug, zlib.compress(raw, level=9, wbits=-15), *keys)
    if len(data) > 2097152:
        raise ValueError("Oversized envelope")
    (ROOT / "assets/models" / f"{slug}.gm3d.enc").write_bytes(data)
    print(slug, len(data), "bytes,", len(points), "vertices,", len(faces), "triangles")
