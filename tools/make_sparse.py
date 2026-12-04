"""Lay out Dynamic Atrio's package with external location (installer/sparse):

    python tools/make_sparse.py dist/sparse-layout

writes the manifest and its three images into that folder. Pack it with
makeappx (Windows SDK) and sign it (docs/avisos-windows.md):

    makeappx pack /nv /o /d dist\\sparse-layout /p dist\\DynamicAtrio-avisos-unsigned.msix
    osslsigncode sign -certs atrio.crt -key atrio.key -in x.msix -out y.msix
    signtool sign /fd SHA256 /f atrio.pfx x.msix

Pack it with makeappx, not as a plain zip: Windows refused a package packed
here (0x8007000B on Add-AppxPackage, its signature "did not verify"), while
makeappx's (ZIP64, data descriptors) registers.

Python with Pillow only.
"""
import io
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from make_msix_assets import icon_frames, logo  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
# (name in the package, canvas px, share of the canvas the icon fills)
IMAGES = (("Assets/StoreLogo.png", 50, 1.0), ("Assets/Square44x44Logo.png", 44, 1.0), ("Assets/Square150x150Logo.png", 150, 0.66))


def png(img):
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()


def lay_out(out):
    frames = icon_frames(ROOT / "crates/poni/res/poni.ico")
    files = [(name, png(logo(frames, px, share))) for name, px, share in IMAGES]
    files.append(("AppxManifest.xml", (ROOT / "installer/sparse/AppxManifest.xml").read_bytes()))
    for name, data in files:
        path = out / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    print(f"{out}: {len(files)} files")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    lay_out(Path(sys.argv[1]))
