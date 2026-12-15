"""Draw the app icons: the tray icon's blue rounded square and white arrow.

    python3 make_icon.py png OUT.png   1024x1024 PNG for the macOS app icon
    python3 make_icon.py ico OUT.ico   Windows icon, 16 to 256 pixels

Uses only the standard library, so there's nothing to install. `just icon`
runs both and turns the PNG into packaging/macos/edgehop.icns.
"""

import struct
import sys
import zlib

SAMPLES = 4  # per axis, for antialiasing
BLUE = (0x2F, 0x6F, 0xEB)
WHITE = (255, 255, 255)
# Sizes Windows uses for the Start menu, Explorer, the taskbar and Settings.
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)


def shape(gx, gy):
    """None outside the icon, else the colour at this point of the tray
    icon's 32-unit grid. Same geometry as tray_icon_image in src/app.rs."""
    dx = max(8 - gx, gx - 24, 0)
    dy = max(8 - gy, gy - 24, 0)
    if dx * dx + dy * dy > 49:
        return None
    shaft = 13 <= gy < 19 and 7 <= gx < 17
    head = 16 <= gx < 25 and abs(gy - 16) < 25 - gx
    return WHITE if shaft or head else BLUE


def render(size, inset):
    """RGBA rows for a size x size image, with the square (grid 1 to 31)
    spanning the pixels between `inset` and `size - inset`."""
    scale = 30 / (size - 2 * inset)
    rows = []
    for y in range(size):
        row = bytearray()
        for x in range(size):
            r = g = b = a = 0
            for sy in range(SAMPLES):
                for sx in range(SAMPLES):
                    c = shape(
                        1 + (x + (sx + 0.5) / SAMPLES - inset) * scale,
                        1 + (y + (sy + 0.5) / SAMPLES - inset) * scale,
                    )
                    if c:
                        r += c[0]
                        g += c[1]
                        b += c[2]
                        a += 1
            if a == 0:
                row += b"\0\0\0\0"
            else:
                # Straight (not premultiplied) alpha, as PNG expects.
                row += bytes((r // a, g // a, b // a, 255 * a // SAMPLES**2))
        rows.append(bytes(row))
    return rows


def png(size, rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    raw = b"".join(b"\0" + row for row in rows)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(images):
    """An .ico holding PNG images, which Windows reads since Vista."""
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = len(header) + 16 * len(images)
    entries = b""
    for size, data in images:
        # Width and height 0 mean 256.
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return header + entries + b"".join(data for _, data in images)


def main():
    kind, out = sys.argv[1], sys.argv[2]
    if kind == "png":
        # macOS app icons fill 824 of 1024 pixels, centered.
        data = png(1024, render(1024, 100))
    elif kind == "ico":
        # Windows icons fill the canvas: the tray icon's 1-pixel margin
        # at 32 pixels, scaled.
        data = ico([(s, png(s, render(s, s / 32))) for s in ICO_SIZES])
    else:
        sys.exit(f"unknown kind {kind!r}: use png or ico")
    with open(out, "wb") as f:
        f.write(data)


if __name__ == "__main__":
    main()
