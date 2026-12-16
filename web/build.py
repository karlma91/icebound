"""Build the static hosting package and a self-contained local HTML edition."""
import base64
import json
import subprocess
import zipfile
from pathlib import Path

web = Path(__file__).resolve().parent
root = web.parent
target = "wasm32-unknown-unknown"
subprocess.run(["cargo", "build", "--locked", "--release", "--bin", "icebound",
                "--target", target], cwd=root, check=True)
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target],
    cwd=root))
build = Path(metadata["target_directory"])
out = build / "web"
out.mkdir(exist_ok=True)
runtime = next(Path(p["manifest_path"]).parent for p in metadata["packages"]
               if p["name"] == "miniquad")
gl = "/*\n" + (runtime / "LICENSE-MIT").read_text() + "*/\n" + (runtime / "js/gl.js").read_text()
js = (web / "icebound.js").read_text()
html = (web / "index.html").read_text()
wasm = (build / target / "release/icebound.wasm").read_bytes()
with zipfile.ZipFile(build / "icebound-web.zip", "w", zipfile.ZIP_DEFLATED) as package:
    for name, contents in [("gl.js", gl.encode()), ("icebound.js", js.encode()),
                           ("index.html", html.encode()), ("icebound.wasm", wasm)]:
        (out / name).write_bytes(contents)
        package.writestr(name, contents)

inline = js.replace('"icebound.wasm"', '"data:application/wasm;base64,' + base64.b64encode(wasm).decode() + '"')
standalone = html.replace('<script src="gl.js"></script>', f"<script>{gl}</script>")
standalone = standalone.replace('<script src="icebound.js"></script>', f"<script>{inline}</script>")
(build / "icebound.html").write_text(standalone)
print(f"Browser releases: {build / 'icebound.html'} and {build / 'icebound-web.zip'}")
