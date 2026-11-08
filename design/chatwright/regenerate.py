"""Rebuild only the maintained launcher assets from the approved D SVG.

Run from any directory with Python 3 and the repository's locked pnpm dependencies.
Tauri generates platform intermediates in a temporary directory; the explicit
allow-list below prevents unused iOS/Windows Store exports entering the repository.
"""

import argparse
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
MASTER = REPO / "public/branding/chatwright-icon.svg"
DESKTOP = (
    "icon.png",
    "32x32.png",
    "64x64.png",
    "128x128.png",
    "128x128@2x.png",
    "icon.ico",
    "icon.icns",
)
DENSITIES = ("mdpi", "hdpi", "xhdpi", "xxhdpi", "xxxhdpi")
ANDROID = ("ic_launcher.png", "ic_launcher_foreground.png", "ic_launcher_round.png")


def canonical_icns(data: bytes) -> bytes:
    """Order ICNS resources by type without re-encoding image or alpha data."""
    header = struct.Struct(">4sI")
    if len(data) < header.size or header.unpack_from(data) != (b"icns", len(data)):
        raise ValueError("Invalid generated ICNS header")
    resources: dict[bytes, bytes] = {}
    offset = header.size
    while offset < len(data):
        if len(data) - offset < header.size:
            raise ValueError("Truncated generated ICNS resource header")
        kind, length = header.unpack_from(data, offset)
        end = offset + length
        if length < header.size or end > len(data) or kind in resources:
            raise ValueError("Invalid or repeated generated ICNS resource")
        resources[kind] = data[offset:end]
        offset = end
    # Tauri iterates a HashMap when creating this container. ICNS images and
    # their alpha masks are addressed by resource type, independently of order.
    return data[: header.size] + b"".join(resources[kind] for kind in sorted(resources))


def main() -> None:
    """Render and either verify or replace the maintained packaging formats."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify maintained assets without replacing them",
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="chatwright-icons-") as temporary:
        output = Path(temporary)
        subprocess.run(
            ["pnpm", "tauri", "icon", str(MASTER), "--output", str(output)],
            cwd=REPO,
            check=True,
        )
        icns = output / "icon.icns"
        icns.write_bytes(canonical_icns(icns.read_bytes()))
        pairs = [(output / name, REPO / "src-tauri/icons" / name) for name in DESKTOP]
        resources = REPO / "src-tauri/gen/android/app/src/main/res"
        pairs.extend(
            (
                output / "android" / f"mipmap-{density}" / name,
                resources / f"mipmap-{density}" / name,
            )
            for density in DENSITIES
            for name in ANDROID
        )
        # Validate all inputs before replacing any maintained asset.
        for source, destination in pairs:
            if not source.is_file() or not destination.parent.is_dir():
                raise FileNotFoundError(
                    f"Missing generated asset or destination: {source}"
                )
        if args.check:
            changed = [
                str(destination.relative_to(REPO))
                for source, destination in pairs
                if (
                    not destination.is_file()
                    or source.read_bytes() != destination.read_bytes()
                )
            ]
            if changed:
                raise SystemExit("Generated assets differ: " + ", ".join(changed))
        else:
            for source, destination in pairs:
                shutil.copyfile(source, destination)
    action = "Verified" if args.check else "Regenerated"
    print(f"{action} {len(pairs)} packaging assets from {MASTER.relative_to(REPO)}")


if __name__ == "__main__":
    main()
