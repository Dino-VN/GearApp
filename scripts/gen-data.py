#!/usr/bin/env python3
"""Embed data files as Blood constants, because Blood cannot include files.

Usage: gen-data.py assets/locales demo/devices.json src/app

assets/decals.webp, beside the locales, goes to src/models.
"""
import base64
import gzip
import pathlib
import sys

locales, demo, out = map(pathlib.Path, sys.argv[1:])

parts = ["/// Generated from assets/locales/*.json by scripts/gen-data.py. Do not edit.\nnamespace gearapp.locales\n"]
for code in ("vi", "en"):
    text = (locales / f"{code}.json").read_text("utf-8")
    assert '"#' not in text
    parts.append(f'\npub const {code.upper()}_JSON: str = r#"{text}"#\n')
(out / "locales.blood").write_text("".join(parts), "utf-8")

packed = base64.b64encode(gzip.compress(demo.read_bytes(), 9, mtime=0)).decode()
(out / "demo_data.blood").write_text(
    "/// demo/devices.json, gzip + base64, by scripts/gen-data.py. Do not edit.\n"
    f'namespace gearapp.demo_data\n\npub const DEVICES: str = "{packed}"\n',
    "utf-8",
)

packed = base64.b64encode((locales.parent / "decals.webp").read_bytes()).decode()
(out.parent / "models" / "decal_data.blood").write_text(
    "/// assets/decals.webp, base64, by scripts/gen-data.py. Do not edit.\n"
    f'namespace gearapp.decal_data\n\npub const ART: str = "{packed}"\n',
    "utf-8",
)
