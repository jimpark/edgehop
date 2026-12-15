"""Draw the app icon: the tray icon's blue rounded square and white arrow,
at app icon size, with the margin macOS app icons use.

Writes a 1024x1024 PNG with only the standard library, so there's nothing to
install. `just icon` turns it into edgehop.icns.

Usage: python3 make_icon.py OUT.png
"""

import struct
import sys
import zlib

SIZE = 1024
# macOS app icons fill 824 of 1024 pixels, centered.
INSET = 100
SPAN = SIZE - 2 * INSET
SAMPLES = 3  # per axis, for antialiasing

BLUE = (0x2F, 0x6F, 0xEB)
WHITE = (255, 255, 255)


def to_grid(px):
    """Map a pixel coordinate to the tray icon's 32-unit grid, where the
    square runs from 1 to 31."""
    return 1 + (px - INSET) * 30 / SPAN


def shape(gx, gy):
    """None outside the icon, else the colour at this grid point. Same
    geometry as tray_icon_image in src/app.rs."""
    dx = max(8 - gx, gx - 24, 0)
    dy = max(8 - gy, gy - 24, 0)
    if dx * dx + dy * dy > 49:
        return None
    shaft = 13 <= gy < 19 and 7 <= gx < 17
    head = 16 <= gx < 25 and abs(gy - 16) < 25 - gx
    return WHITE if shaft or head else BLUE


def pixel(x, y):
    r = g = b = a = 0
    for sy in range(SAMPLES):
        for sx in range(SAMPLES):
            c = shape(
                to_grid(x + (sx + 0.5) / SAMPLES),
                to_grid(y + (sy + 0.5) / SAMPLES),
            )
            if c:
                r += c[0]
                g += c[1]
                b += c[2]
                a += 1
    if a == 0:
        return b"\0\0\0\0"
    # Straight (not premultiplied) alpha, as PNG expects.
    return bytes((r // a, g // a, b // a, 255 * a // SAMPLES**2))


def write_png(path, rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    raw = b"".join(b"\0" + row for row in rows)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)))
        f.write(chunk(b"IDAT", zlib.compress(raw, 9)))
        f.write(chunk(b"IEND", b""))


def main():
    rows = [b"".join(pixel(x, y) for x in range(SIZE)) for y in range(SIZE)]
    write_png(sys.argv[1], rows)


if __name__ == "__main__":
    main()
