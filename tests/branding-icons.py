# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow==12.3.0"]
# ///
"""Validate Tauri-generated icon formats against the approved D vector master."""

from __future__ import annotations

import argparse
import json
import xml.etree.ElementTree as ET
from collections import Counter, deque
from pathlib import Path

from PIL import Image

REPO = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT = REPO / ".internal/test-results/branding"
BLUE = (1, 108, 214)


def inspect(image: Image.Image, label: str) -> dict:
    """Measure the opaque inner tile, excluding antialiased transparent corners."""
    image = image.convert("RGBA")
    size, height = image.size
    assert size == height
    assert image.getpixel((0, 0))[3] == 0, label
    assert image.getpixel((size // 2, size // 8)) == (*BLUE, 255), label
    blue = Counter(
        pixel[:3]
        for pixel in image.get_flattened_data()
        if pixel[3] == 255 and pixel[0] < 32 and 80 <= pixel[1] <= 140 and pixel[2] > 180
    )
    assert blue.most_common(1)[0][0] == BLUE, label
    margin = size // 8
    mask = set()
    weighted = []
    for y in range(margin, size - margin):
        for x in range(margin, size - margin):
            red = image.getpixel((x, y))[0]
            weight = max(0, (red - 1) / 254)
            if weight:
                weighted.append((x + 0.5, y + 0.5, weight))
            if weight >= 0.5:
                mask.add((x, y))
    count = 0
    while mask:
        queue = deque([mask.pop()])
        count += 1
        while queue:
            x, y = queue.popleft()
            for point in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if point in mask:
                    mask.remove(point)
                    queue.append(point)
    assert count == 2, (label, count)
    total = sum(item[2] for item in weighted)
    centre = [sum(item[axis] * item[2] for item in weighted) / total for axis in (0, 1)]
    assert all(abs(value - size / 2) < 0.8 for value in centre), (label, centre)
    return {
        "asset": label,
        "pixels": size,
        "alphaCorner": 0,
        "blue": "#016CD6",
        "quotationComponents": count,
        "inkCentre": [round(value, 3) for value in centre],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    output = parser.parse_args().output
    output.mkdir(parents=True, exist_ok=True)
    approved = REPO / "public/branding/chatwright-icon.svg"
    root = ET.fromstring(approved.read_text())
    assert root.attrib["viewBox"] == "0 0 64 64"
    tile = next(node for node in root if node.attrib.get("id") == "launcher-tile")
    assert tile.attrib == {
        "id": "launcher-tile",
        "width": "64",
        "height": "64",
        "rx": "15",
        "fill": "#016CD6",
    }
    namespace = {"svg": "http://www.w3.org/2000/svg"}
    forms = root.findall(".//svg:path", namespace)
    assert len(forms) == 2
    assert all(
        node.attrib["d"]
        == "M16 48H28V34H20C20 29 23 26 28 25V17C18 19 12 27 12 37V44Q12 48 16 48Z"
        for node in forms
    )
    response = next(node for node in root.iter() if node.attrib.get("id") == "spoken-response")
    assert response.attrib["transform"] == "rotate(180 32 32)"
    records = []
    expected = {
        "icon.png": 512,
        "32x32.png": 32,
        "64x64.png": 64,
        "128x128.png": 128,
        "128x128@2x.png": 256,
    }
    for name, size in expected.items():
        image = Image.open(REPO / "src-tauri/icons" / name)
        assert image.size == (size, size)
        records.append(inspect(image, name))
    ico = Image.open(REPO / "src-tauri/icons/icon.ico")
    for size in sorted(ico.ico.sizes()):
        records.append(inspect(ico.ico.getimage(size), f"icon.ico:{size[0]}"))
    icns = Image.open(REPO / "src-tauri/icons/icon.icns")
    for representation in sorted(icns.info["sizes"]):
        records.append(inspect(icns.icns.getimage(representation), f"icon.icns:{representation}"))
    for size in (16, 24, 32, 64, 128, 256):
        proofs = output / "icon-proof"
        proofs.mkdir(exist_ok=True)
        image = (
            ico.ico.getimage((size, size))
            if size in (16, 24)
            else Image.open(
                REPO
                / "src-tauri/icons"
                / (f"{size}x{size}.png" if size != 256 else "128x128@2x.png")
            )
        )
        image.save(proofs / f"{size}x{size}.png")
        assert image.size == (size, size)
        records.append(inspect(image, f"production proof:{size}"))
    result = {
        "status": "passed",
        "approvedGeometryUnchanged": True,
        "opticalAdjustments": "None",
        "generator": "Existing tauri-cli 2.12.0 icon command",
        "representations": records,
    }
    (output / "icons.json").write_text(json.dumps(result, indent=2) + "\n")
    cells = "".join(
        f'<figure><img src="icon-proof/{size}x{size}.png" width="{size}" height="{size}" alt="ChatWright {size} pixel icon"><figcaption>{size} × {size}</figcaption></figure>'
        for size in (16, 24, 32, 64, 128, 256)
    )
    (output / "icons.html").write_text(
        f'<!doctype html><html lang="en-GB"><meta charset="utf-8"><title>ChatWright production icon proofs</title><style>body{{margin:0;font:14px sans-serif}}section{{padding:32px;display:flex;align-items:center;gap:24px}}figure{{margin:0;text-align:center}}img{{display:block;margin:0 auto 16px}}.dark{{background:#1d1e1d;color:#eeefec}}</style><h1>ChatWright / Tauri icon exports</h1><section>{cells}</section><section class="dark">{cells}</section></html>\n'
    )
    print(
        f"Passed {len(records)} PNG/ICO/ICNS representations; alpha, exact blue, two forms and centring."
    )
