#!/usr/bin/env python3
"""Embed data files as Blood constants, because Blood cannot include files.

Usage: gen-data.py assets/locales demo/devices.json src/app

assets/decals.webp and assets/whats-new.json, beside the locales, go to src/models and src/app.
The second says what is new in a version, at most five lines in both languages. A version without an entry shows nothing.
"""
import base64
import gzip
import json
import pathlib
import re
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

news = json.loads((locales.parent / "whats-new.json").read_text("utf-8"))
rows = []
for version in sorted(news, key=lambda v: [int(n) for n in v.split(".")], reverse=True):
    entry = news[version]
    assert re.fullmatch(r"\d+\.\d+\.\d+", version) and set(entry) == {"vi", "en"}, version
    assert 1 <= len(entry["vi"]) == len(entry["en"]) <= 5, version
    for vi, en in zip(entry["vi"], entry["en"]):
        assert vi.strip() and en.strip() and '"#' not in vi + en and "\n" not in vi + en, version
        rows.append(f'    News {{ version: "{version}", vi: r#"{vi}"#, en: r#"{en}"# }}\n')
(out / "whats_new_data.blood").write_text(
    "/// Generated from assets/whats-new.json by scripts/gen-data.py, newest first. Do not edit.\n"
    f"namespace gearapp\n\nconst NEWS: [News; {len(rows)}] = [\n{''.join(rows)}]\n",
    "utf-8",
)
