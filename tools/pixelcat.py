"""Pixel-art Luna (Siberian silver tabby) drafts.

Each design is built from simple shapes on a small grid; outlines are added
automatically. Run:  python3 tools/pixelcat.py OUTDIR
"""
import math
import sys
from PIL import Image, ImageDraw, ImageFont

# Palette taken from the reference photo: silver tabby, white ruff, teal eyes.
PAL = {
    "K": (38, 39, 45),      # outline
    "D": (70, 72, 80),      # tabby stripes
    "G": (122, 125, 134),   # shadow fur
    "M": (158, 161, 169),   # mid fur
    "L": (196, 198, 204),   # light fur
    "S": (226, 227, 230),   # silver highlight
    "W": (247, 246, 242),   # white ruff / muzzle / paws
    "E": (78, 178, 160),    # teal eye
    "e": (140, 214, 190),   # eye shine side
    "P": (24, 36, 36),      # pupil
    "N": (214, 132, 140),   # nose
    "p": (232, 168, 172),   # inner ear
    "w": (255, 255, 255),   # eye glint
}


class Grid:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = [[None] * w for _ in range(h)]

    def get(self, x, y):
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.px[y][x]
        return None

    def set(self, x, y, c):
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[y][x] = c

    def ellipse(self, cx, cy, rx, ry, c, only_filled=False):
        for y in range(self.h):
            for x in range(self.w):
                if ((x + 0.5 - cx) / rx) ** 2 + ((y + 0.5 - cy) / ry) ** 2 <= 1.0:
                    if not only_filled or self.px[y][x] is not None:
                        self.px[y][x] = c

    def rect(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.set(x, y, c)

    def poly(self, pts, c):
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        for y in range(int(min(ys)), int(max(ys)) + 1):
            for x in range(int(min(xs)), int(max(xs)) + 1):
                if point_in_poly(x + 0.5, y + 0.5, pts):
                    self.set(x, y, c)

    def fluff(self, cx, cy, rx, ry, c, step=3, seed=1):
        """Little tufts sticking out of an ellipse's edge (fur!)."""
        n = int(2 * math.pi * max(rx, ry) / step)
        for i in range(n):
            a = i / n * 2 * math.pi
            k = ((i * 7 + seed * 13) % 5) / 10.0
            x = cx + math.cos(a) * (rx + 0.6 + k)
            y = cy + math.sin(a) * (ry + 0.6 + k)
            self.set(int(x), int(y), c)

    def recolor_where(self, pred, c):
        for y in range(self.h):
            for x in range(self.w):
                if self.px[y][x] is not None and pred(x, y, self.px[y][x]):
                    self.px[y][x] = c

    def outline(self):
        out = [row[:] for row in self.px]
        for y in range(self.h):
            for x in range(self.w):
                if self.px[y][x] is None:
                    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        n = self.get(x + dx, y + dy)
                        if n is not None and n != "K":
                            out[y][x] = "K"
                            break
        self.px = out

    def image(self, scale):
        img = Image.new("RGBA", (self.w * scale, self.h * scale), (0, 0, 0, 0))
        d = ImageDraw.Draw(img)
        for y in range(self.h):
            for x in range(self.w):
                c = self.px[y][x]
                if c:
                    d.rectangle([x * scale, y * scale, (x + 1) * scale - 1, (y + 1) * scale - 1], fill=PAL[c] + (255,))
        return img


def point_in_poly(x, y, pts):
    inside = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi + 1e-9) + xi:
            inside = not inside
        j = i
    return inside


def shade(g, cx, cy, rx, ry, keep=("W", "E", "e", "P", "N", "p", "w", "D")):
    """Light from the top-left: highlight top, shadow bottom of a fur mass."""
    def f(x, y, c):
        if c in keep:
            return False
        return True
    for y in range(g.h):
        for x in range(g.w):
            c = g.px[y][x]
            if c is None or c in keep:
                continue
            t = ((x + 0.5 - cx) / rx) * 0.45 + ((y + 0.5 - cy) / ry) * 0.9
            if t < -0.55:
                g.px[y][x] = "S"
            elif t < -0.1:
                g.px[y][x] = "L"
            elif t < 0.55:
                g.px[y][x] = "M"
            else:
                g.px[y][x] = "G"


# ---------------------------------------------------------------- design A
def design_a():
    """Classic: side view walking, 3/4 face, long fluffy tail. 48x34"""
    g = Grid(48, 34)
    # tail: thick fluffy plume curving up behind
    for i in range(14):
        t = i / 13
        x = 13 - 9 * t + 3 * math.sin(t * 2.2)
        y = 22 - 14 * t
        r = 3.4 - 0.6 * t
        g.ellipse(x, y, r, r, "M")
    # body
    g.ellipse(20, 22, 13, 7.5, "M")
    g.fluff(20, 22, 13, 7.5, "M", step=2.4, seed=2)
    # legs
    for lx in (10, 15, 26, 31):
        g.rect(lx, 26, lx + 3, 31, "M")
        g.rect(lx, 30, lx + 3, 31, "W")
    # head with big ruff
    g.ellipse(36, 15, 8.5, 8, "M")
    g.fluff(36, 16, 8.5, 8, "M", step=2.2, seed=5)
    # ears
    g.poly([(29, 11), (30, 2), (35, 8)], "M")
    g.poly([(38, 8), (43, 2), (44, 11)], "M")
    g.poly([(30.5, 9), (31, 4.5), (33.5, 8)], "p")
    g.poly([(39.5, 8), (42.5, 4.5), (42.5, 9)], "p")
    shade(g, 22, 14, 22, 12)
    # white ruff (chest/neck), muzzle, belly
    g.ellipse(33, 23, 5.5, 5, "W", only_filled=True)
    g.ellipse(38, 19.5, 4.2, 2.8, "W", only_filled=True)
    g.ellipse(20, 28, 9, 2.2, "L", only_filled=True)
    # tabby stripes on body (vertical arcs)
    for sx in (11, 15, 19, 23):
        for y in range(16, 26):
            x = sx + int(round(math.sin((y - 16) / 3.2) * 1.2))
            if g.get(x, y) in ("M", "L", "G", "S"):
                g.set(x, y, "D")
    # tail rings
    for i in range(3):
        t = 0.25 + i * 0.25
        x = 13 - 9 * t + 3 * math.sin(t * 2.2)
        y = 22 - 14 * t
        for dx in range(-3, 4):
            if g.get(int(x + dx), int(y)) in ("M", "L", "G", "S"):
                g.set(int(x + dx), int(y), "D")
    # forehead "M" and cheek stripes
    for (x, y) in [(33, 9), (34, 10), (35, 9), (36, 10), (37, 9), (35, 11), (35, 12)]:
        g.set(x, y, "D")
    for (x, y) in [(29, 15), (30, 15), (29, 17), (30, 17)]:
        g.set(x, y, "D")
    # leg stripes
    for lx in (10, 15, 26, 31):
        g.set(lx + 1, 27, "D")
        g.set(lx + 2, 27, "D")
    # eyes (3/4 view: two eyes, far one smaller)
    for ex in (33, 39):
        g.rect(ex, 14, ex + 2, 15, "E")
        g.set(ex + 1, 14, "P")
        g.set(ex + 1, 15, "P")
        g.set(ex, 14, "w")
    # nose + mouth
    g.set(37, 18, "N")
    g.set(36, 18, "N")
    g.set(36, 19, "K")
    g.outline()
    return g


# ---------------------------------------------------------------- design B
def design_b():
    """Chibi: big round head, small body, very fluffy. 36x32"""
    g = Grid(36, 32)
    # tail
    for i in range(10):
        t = i / 9
        x = 8 - 5 * t
        y = 22 - 12 * t + 2 * math.sin(t * 3)
        g.ellipse(x, y, 3.2 - t, 3.2 - t, "M")
    # body
    g.ellipse(14, 23, 8.5, 6.5, "M")
    g.fluff(14, 23, 8.5, 6.5, "M", step=2.2, seed=3)
    for lx in (8, 12, 17, 21):
        g.rect(lx, 27, lx + 2, 30, "M")
        g.rect(lx, 29, lx + 2, 30, "W")
    # big head
    g.ellipse(23, 14, 10, 9, "M")
    g.fluff(23, 15, 10, 9, "M", step=2.0, seed=7)
    g.poly([(14, 10), (15, 0), (21, 6)], "M")
    g.poly([(25, 6), (31, 0), (32, 10)], "M")
    g.poly([(15.5, 8), (16, 2.5), (19.5, 6)], "p")
    g.poly([(26.5, 6), (30, 2.5), (30.5, 8)], "p")
    shade(g, 18, 12, 18, 13)
    g.ellipse(23, 19.5, 6.5, 3.6, "W", only_filled=True)   # muzzle + ruff
    g.ellipse(19, 25, 4.5, 4, "W", only_filled=True)       # chest
    for (x, y) in [(20, 7), (21, 8), (22, 7), (23, 8), (24, 7), (22, 9), (22, 10)]:
        g.set(x, y, "D")
    for (x, y) in [(14, 14), (15, 14), (14, 16), (15, 16), (31, 14), (32, 14), (31, 16), (32, 16)]:
        g.set(x, y, "D")
    for sx in (8, 11, 14):
        for y in range(18, 27):
            if g.get(sx, y) in ("M", "L", "G", "S"):
                g.set(sx, y, "D")
    # big teal eyes
    for ex in (18, 26):
        g.rect(ex, 12, ex + 3, 15, "E")
        g.rect(ex + 1, 13, ex + 2, 15, "P")
        g.set(ex, 12, "w")
        g.set(ex + 3, 15, "e")
    g.set(22, 18, "N")
    g.set(23, 18, "N")
    g.set(22, 19, "K")
    g.set(23, 19, "K")
    g.outline()
    return g


# ---------------------------------------------------------------- design C
def design_c():
    """Majestic: sitting, facing you, huge mane like the photo. 34x38"""
    g = Grid(34, 38)
    # tail wrapped around front paws
    for i in range(12):
        t = i / 11
        x = 27 - 18 * t
        y = 33 + 1.5 * math.sin(t * 3.1)
        g.ellipse(x, y, 3, 2.6, "M")
    # body (pear) and mane
    g.ellipse(17, 26, 11, 10, "M")
    g.fluff(17, 26, 11, 10, "M", step=2.2, seed=4)
    g.ellipse(17, 17, 10.5, 6, "M")
    g.fluff(17, 18, 11, 6.5, "M", step=2.0, seed=9)
    # head
    g.ellipse(17, 11, 8.5, 7.5, "M")
    g.poly([(9, 8), (9.5, 0), (15, 5)], "M")
    g.poly([(19, 5), (24.5, 0), (25, 8)], "M")
    g.poly([(10.5, 6), (10.8, 2), (13.5, 5)], "p")
    g.poly([(20.5, 5), (23.2, 2), (23.5, 6)], "p")
    shade(g, 14, 14, 16, 20)
    # white ruff bib, muzzle, paws
    g.poly([(11, 17), (23, 17), (21, 30), (17, 34), (13, 30)], "W")
    g.ellipse(17, 15, 4.5, 2.6, "W", only_filled=True)
    g.rect(12, 33, 15, 35, "W")
    g.rect(19, 33, 22, 35, "W")
    # tabby: forehead M, cheek lines, side stripes, tail rings
    for (x, y) in [(14, 6), (15, 7), (16, 6), (17, 7), (18, 6), (19, 7), (20, 6), (17, 8), (17, 9)]:
        g.set(x, y, "D")
    for (x, y) in [(9, 11), (10, 11), (9, 13), (10, 13), (24, 11), (25, 11), (24, 13), (25, 13)]:
        g.set(x, y, "D")
    for sx in (8, 10, 24, 26):
        for y in range(20, 31):
            if g.get(sx, y) in ("M", "L", "G", "S"):
                g.set(sx, y, "D")
    for t in (0.2, 0.45, 0.7):
        x = int(27 - 18 * t)
        for dy in range(-2, 3):
            if g.get(x, 33 + dy) in ("M", "L", "G", "S"):
                g.set(x, 33 + dy, "D")
    # eyes
    for ex in (12, 19):
        g.rect(ex, 10, ex + 2, 12, "E")
        g.set(ex + 1, 10, "P")
        g.set(ex + 1, 11, "P")
        g.set(ex + 1, 12, "P")
        g.set(ex, 10, "w")
    g.set(16, 14, "N")
    g.set(17, 14, "N")
    g.set(18, 14, "N")
    g.set(17, 15, "N")
    g.set(16, 16, "K")
    g.set(18, 16, "K")
    g.outline()
    return g


def sheet(out):
    designs = [
        ("A · Classic", "side view, long plume tail", design_a()),
        ("B · Chibi", "big head, extra cute", design_b()),
        ("C · Majestic", "sits facing you, huge mane", design_c()),
    ]
    big = 9
    pad = 40
    imgs = [(t, s, g.image(big), g.image(3)) for t, s, g in designs]
    W = sum(i[2].width for i in imgs) + pad * (len(imgs) + 1)
    H = max(i[2].height for i in imgs) + 200
    bg = Image.new("RGBA", (W, H), (236, 232, 224, 255))
    d = ImageDraw.Draw(bg)
    try:
        font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 30)
        small = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 20)
    except OSError:
        font = small = ImageFont.load_default()
    x = pad
    for title, sub, img, actual in imgs:
        y = H - 170 - img.height
        bg.alpha_composite(img, (x, y))
        d.text((x, H - 150), title, fill=(40, 40, 46), font=font)
        d.text((x, H - 110), sub, fill=(90, 90, 98), font=small)
        d.text((x, H - 75), "actual size on screen:", fill=(90, 90, 98), font=small)
        bg.alpha_composite(actual, (x + 250, H - 90 - actual.height // 2))
        x += img.width + pad
    d.text((pad, 20), "Luna — pixel drafts (Siberian silver tabby)", fill=(40, 40, 46), font=font)
    bg.save(out)


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "luna-drafts.png"
    sheet(out)
    print(out)
