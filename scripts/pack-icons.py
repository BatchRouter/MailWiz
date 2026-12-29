"""Rebuild assets/mailwiz.icns from MailWiz's canonical 1024-pixel mark using Pillow."""
from pathlib import Path
from PIL import Image

assets = Path(__file__).resolve().parents[1] / "assets"
with Image.open(assets / "mailwiz.png") as original:
    if original.size != (1024, 1024):
        raise SystemExit("Expected the 1024 pixel PNG")
    image = original.convert("RGBA")
    image.save(assets / "mailwiz.icns", "ICNS")
    with Image.open(assets / "mailwiz.icns") as icon:
        icon.load()
        assert icon.size == image.size and icon.convert("RGBA").tobytes() == image.tobytes()
        print("Verified MailWiz full-resolution Mac icon and sizes", icon.info["sizes"])
