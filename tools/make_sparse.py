"""Pack Dynamic Atrio's package with external location (installer/sparse), unsigned:

    python tools/make_sparse.py dist/DynamicAtrio-avisos.msix

It holds the manifest and three images, nothing else, so it is packed here
instead of with makeappx (which also works: `makeappx pack /nv /d <layout>`).
An MSIX is a zip whose files are listed, with a SHA-256 per 64 KB block, in
AppxBlockMap.xml, plus [Content_Types].xml. Files are stored, not deflated,
so each block is just a hash. Sign it afterwards (docs/avisos-windows.md):

    osslsigncode sign -certs atrio.crt -key atrio.key -in x.msix -out y.msix
    signtool sign /fd SHA256 /f atrio.pfx x.msix

Python with Pillow only.
"""
import base64
import hashlib
import io
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from make_msix_assets import icon_frames, logo  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BLOCK = 64 * 1024
# (name in the package, canvas px, share of the canvas the icon fills)
IMAGES = (("Assets/StoreLogo.png", 50, 1.0), ("Assets/Square44x44Logo.png", 44, 1.0), ("Assets/Square150x150Logo.png", 150, 0.66))
# A fixed time, so the same inputs give the same package.
STAMP = (2026, 12, 4, 0, 0, 0)


def png(img):
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()


def block_map(files):
    lines = [
        '<?xml version="1.0" encoding="UTF-8" standalone="no"?>',
        '<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">',
    ]
    for name, data in files:
        # Local file header: 30 bytes plus the name; no extra field (see pack()).
        lfh = 30 + len(name.encode("utf-8"))
        lines.append(f'<File Name="{name.replace("/", chr(92))}" Size="{len(data)}" LfhSize="{lfh}">')
        for i in range(0, max(len(data), 1), BLOCK):
            digest = base64.b64encode(hashlib.sha256(data[i : i + BLOCK]).digest()).decode()
            lines.append(f'<Block Hash="{digest}"/>')
        lines.append("</File>")
    lines.append("</BlockMap>")
    return "\r\n".join(lines).encode("utf-8")


CONTENT_TYPES = (
    '<?xml version="1.0" encoding="UTF-8"?>'
    '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="png" ContentType="image/png"/>'
    '<Override PartName="/AppxManifest.xml" ContentType="application/vnd.ms-appx.manifest+xml"/>'
    '<Override PartName="/AppxBlockMap.xml" ContentType="application/vnd.ms-appx.blockmap+xml"/>'
    # Listed already, so signing has nothing to add here (osslsigncode 2.8 rewrites a stored
    # [Content_Types].xml deflated but still marked stored, which Windows refuses).
    '<Override PartName="/AppxSignature.p7x" ContentType="application/vnd.ms-appx.signature"/>'
    "</Types>"
).encode("utf-8")


def pack(out):
    frames = icon_frames(ROOT / "crates/poni/res/poni.ico")
    files = [(name, png(logo(frames, px, share))) for name, px, share in IMAGES]
    files.append(("AppxManifest.xml", (ROOT / "installer/sparse/AppxManifest.xml").read_bytes()))
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_STORED) as z:
        for name, data in files + [("AppxBlockMap.xml", block_map(files)), ("[Content_Types].xml", CONTENT_TYPES)]:
            info = zipfile.ZipInfo(name, STAMP)
            info.compress_type = zipfile.ZIP_STORED
            info.create_system = 0
            z.writestr(info, data)
    # The block map's LfhSize has to be what was written.
    with zipfile.ZipFile(out) as z, open(out, "rb") as f:
        for info in z.infolist():
            f.seek(info.header_offset + 26)
            n, extra = int.from_bytes(f.read(2), "little"), int.from_bytes(f.read(2), "little")
            if extra:
                sys.exit(f"{info.filename}: unexpected extra field in its local header")
            assert n == len(info.filename.encode("utf-8"))
    print(f"{out}: {out.stat().st_size} bytes, {len(files)} files")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    pack(Path(sys.argv[1]))
