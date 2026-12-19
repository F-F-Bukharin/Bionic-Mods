"""Makes the panel's brand logos: assets/logos/<name>.* -> src/logo_<name>.b64 (64x64 PNG, base64).

Run from anywhere: python tools/gen-logos.py   (needs Pillow). Each logo is fitted inside a
transparent 64x64 square, so the panel's fixed-size <img> never stretches a wide one. The Qwen
logo (src/logo.b64) is already 64 px and is not touched.
"""
import base64
import io
import pathlib

from PIL import Image

root = pathlib.Path(__file__).resolve().parent.parent
LOGOS = {"mistral": "mistral.webp", "spark": "spark.png", "nanbeige": "nanbeige.png"}

for name, file in LOGOS.items():
    im = Image.open(root / "assets" / "logos" / file).convert("RGBA")
    im.thumbnail((64, 64), Image.LANCZOS)
    tile = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    tile.paste(im, ((64 - im.width) // 2, (64 - im.height) // 2))
    out = io.BytesIO()
    tile.save(out, "PNG", optimize=True)
    (root / "src" / f"logo_{name}.b64").write_text(base64.b64encode(out.getvalue()).decode("ascii"), encoding="ascii")
    print(f"{name}: {len(out.getvalue())} bytes png, {len(base64.b64encode(out.getvalue()))} bytes base64")
