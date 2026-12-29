"""Builds the zip for the Releases page: python tools/release.py

The version comes from Cargo.toml. Folder names of this PC are kept out of the files. The zip lands in dist/."""
import os, re, subprocess, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
version = re.search(r'^version = "(.+?)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]

home = Path.home()
cargo = Path(os.environ.get("CARGO_HOME", home / ".cargo"))
hide = {str(ROOT): "src", str(cargo): "cargo", str(home): "home"}
flags = "\x1f".join(f"--remap-path-prefix={a}={b}" for a, b in hide.items())
env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS=flags, CARGO_TARGET_DIR=str(OUT))
for what in (["--lib"], ["-p", "logic"]):
    subprocess.run(["cargo", "build", "--release", "--locked", *what], cwd=ROOT, env=env, check=True)

files = {"dxgi.dll": OUT / "release" / "dxgi.dll", "couchcoop.dll": OUT / "release" / "logic.dll"}
for name, p in files.items():
    data = p.read_bytes().lower()
    for word in (home.name.lower(), str(ROOT).lower()):
        for form in (word.encode(), word.encode("utf-16-le"), word.replace("\\", "/").encode()):
            if form in data:
                raise SystemExit(f"{name} contains '{word}': not packed")

(ROOT / "dist").mkdir(exist_ok=True)
zip_ = ROOT / "dist" / f"sims4-couch-coop-{version}.zip"
with zipfile.ZipFile(zip_, "w", zipfile.ZIP_DEFLATED) as z:
    for name, p in files.items():
        z.write(p, f"Copy into Game-Bin/{name}")
    # with ReShade, which is dxgi.dll itself and loads ours through [PROXY] in ReShade.ini: the same loader, another name
    z.write(files["dxgi.dll"], "Only with ReShade/couchcoop-reshade.dll")
    z.write(files["couchcoop.dll"], "Only with ReShade/couchcoop.dll")
    for extra in ("README.md", "LICENSE"):
        z.write(ROOT / extra, extra)
print(zip_, zip_.stat().st_size, "bytes")
