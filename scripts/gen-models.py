"""Writes assets/models/models.json: the hash of every 3D model. Installed apps read it from the
branch v2 and download a model whose hash is another than that of their own.

Run it after changing a model; with --check it only tells whether the list is up to date.
"app" (first version that can show a model) and "names" (mice in small letters, for models newer
than the app) are written by hand and kept."""
import hashlib
import json
import pathlib
import sys

folder = pathlib.Path(__file__).resolve().parent.parent / "assets" / "models"
target = folder / "models.json"
old = {}
if target.exists():
    old = {m["slug"]: m for m in json.loads(target.read_text(encoding="utf-8"))["models"]}
models = []
for file in sorted(folder.glob("*.gm3d.enc")):
    slug = file.name.removesuffix(".gm3d.enc")
    # Private copies, see .gitignore.
    if slug.startswith("shark-"):
        continue
    data = file.read_bytes()
    past = old.get(slug, {})
    models.append({"slug": slug, "sha256": hashlib.sha256(data).hexdigest(), "size": len(data), "app": past.get("app", ""), "names": past.get("names", [])})
text = '{"models": [\n' + ",\n".join("  " + json.dumps(m) for m in models) + "\n]}\n"
if "--check" in sys.argv:
    if not target.exists() or target.read_text(encoding="utf-8") != text:
        sys.exit("assets/models/models.json is out of date: run python scripts/gen-models.py")
else:
    target.write_text(text, encoding="utf-8", newline="\n")
