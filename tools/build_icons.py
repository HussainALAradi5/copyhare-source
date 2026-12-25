"""Builds src-tauri/icons/icon.ico and the small PNGs from the two design sources, per design/logo.md:
16 to 64 px use the simpler drawing (source-small.png), 128 px and up the full emblem (source.png).

Run after `npx tauri icon src-tauri/icons/source.png -o src-tauri/icons`:
    python tools/build_icons.py
"""
import io
import struct
from pathlib import Path

from PIL import Image

ICONS = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
SMALL = (16, 24, 32, 48, 64)
LARGE = (128, 256)


def image(size: int) -> Image.Image:
    source = ICONS / ("source-small.png" if size in SMALL else "source.png")
    return Image.open(source).convert("RGBA").resize((size, size), Image.LANCZOS)


def write_ico(path: Path, sizes) -> None:
    """ICO with PNG entries (Windows Vista and later read them at every size)."""
    blobs = []
    for size in sizes:
        buffer = io.BytesIO()
        image(size).save(buffer, "PNG")
        blobs.append((size, buffer.getvalue()))
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    entries, data = b"", b""
    for size, blob in blobs:
        side = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    path.write_bytes(header + entries + data)


def main() -> None:
    write_ico(ICONS / "icon.ico", SMALL + LARGE)
    for size in (32, 64):
        image(size).save(ICONS / f"{size}x{size}.png")
    print("icon.ico", SMALL + LARGE, "and 32x32.png, 64x64.png from the small drawing")


if __name__ == "__main__":
    main()
