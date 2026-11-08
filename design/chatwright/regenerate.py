"""Rebuild only the maintained launcher assets from the approved D SVG.

Run from any directory with Python 3 and the repository's locked pnpm dependencies.
Tauri generates platform intermediates in a temporary directory; the explicit
allow-list below prevents unused iOS/Windows Store exports entering the repository.
"""

import shutil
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


def main() -> None:
    """Render the approved geometry and copy the packaging formats we maintain."""
    with tempfile.TemporaryDirectory(prefix="chatwright-icons-") as temporary:
        output = Path(temporary)
        subprocess.run(
            ["pnpm", "tauri", "icon", str(MASTER), "--output", str(output)],
            cwd=REPO,
            check=True,
        )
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
                raise FileNotFoundError(f"Missing generated asset or destination: {source}")
        for source, destination in pairs:
            shutil.copyfile(source, destination)
    print(f"Regenerated {len(pairs)} packaging assets from {MASTER.relative_to(REPO)}")


if __name__ == "__main__":
    main()
