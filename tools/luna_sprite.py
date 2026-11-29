"""Luna, a small pixel-art Siberian silver tabby (original art, VS Code Pets-like style).

Frames are hand-placed pixel grids. Run:  python3 tools/luna_sprite.py OUT.png
"""
import sys
from PIL import Image, ImageDraw, ImageFont

PAL = {
    "K": (40, 41, 48),      # outline
    "D": (84, 87, 97),      # tabby stripes
    "G": (128, 131, 141),   # fur shadow
    "M": (164, 167, 176),   # fur
    "L": (204, 206, 212),   # fur light
    "W": (246, 245, 240),   # white chest / muzzle / paws
    "E": (72, 186, 164),    # teal eye
    "P": (22, 34, 34),      # pupil
    "N": (226, 140, 150),   # nose / inner ear
}

# Facing right. 30 x 21.  '.' = transparent
HEAD_BODY = """
...................K.....K....
..................KNK...KNK...
..KK..............KMNKKKKNMK..
.KLLK............KLMDMDMDMMMK.
KLLMK............KLMMMDMMMMMK.
KLMLK...........KLLMMMMMMMMMMK
KDDDK...........KLMEPMMMMEPMMK
KLMLK...........KLMEPMMMMEPMMK
KMLMK..........KLLLMMMWNWMMMMK
.KDDDK.........KLLLWWWWWWWMMK.
.KMLMK.........KLLWWWWWWWWMK..
.KMLLMK....KKKKKLWWWWWWWWWK...
..KMLLMKKKKLLLLLLWWWWWWWWWK...
..KGMMLLLLMMDMMDMMWWWWWWWK....
...KGMMMMMMDMMMDMWMWWWWWK.....
...KGGMMMMDMMMDMMMWWWWWWK.....
....KGGMMMMMMMMMMMMWWWWK......
....KGGGMMMMMMMMMMMMMMMK......
"""

LEGS_STAND = """
.....KGGGGGGGGGGGGGGGGK.......
.....KWWKKWWK...KWWKKWWK......
......KK..KK.....KK..KK.......
"""
LEGS_A = """
.....KGGKGGGGGGGGGGKGGK.......
....KWWK.KWWK...KWWK.KWWK.....
.....KK...KK.....KK...KK......
"""
LEGS_B = """
.....KGGGKGGGGGGGGKGGGK.......
......KWWKWWK....KWWKWWK......
.......KK.KK......KK.KK.......
"""

def rows_of(s):
    return [r.ljust(30, ".") for r in s.strip("\n").split("\n")]

def blink(rows):
    out = list(rows)
    out[6] = out[6].replace("EP", "MM")
    out[7] = out[7].replace("EP", "KK")
    return out

SIT = "\n".join(rows_of(HEAD_BODY) + rows_of(LEGS_STAND))
BLINK = "\n".join(blink(rows_of(HEAD_BODY)) + rows_of(LEGS_STAND))
# walking: legs alternate, and the body bobs up a pixel on the passing frames
WALK1 = "\n".join(rows_of(HEAD_BODY) + rows_of(LEGS_A))
WALK2 = "\n".join(["." * 30] + rows_of(HEAD_BODY)[:-0 or None] + rows_of(LEGS_B))
WALK2 = "\n".join(WALK2.split("\n")[1:])  # same height; bob handled at runtime

SLEEP = """
..............................
..............................
..............................
..............................
..............................
..............................
....................K.....K...
...................KNK...KNK..
.KKK...............KMNKKKKNMK.
KLLLK.............KLMDMDMDMMMK
KDDDK.............KLMMMDMMMMMK
KLMLK....KKKKKKKKKLMMMMMMMMMMK
.KDDDKKKKLLLLLLLLKLMKKMMMMKKMK
..KLMLLLLMMDMMDMMKLLMMMWNWMMK.
..KGMMMMMDMMMDMMMKLLLWWWWWWMK.
...KGMMMDMMMDMMMMMKLWWWWWWMK..
...KGGMMMMMMMMMMMMMKWWWWWWK...
....KGGGGGGGGGGGGGGGKWWWWK....
....KKKKKKKKKKKKKKKKKKKKKK....
..............................
..............................
"""

def grid(s):
    rows = [r for r in s.strip("\n").split("\n")]
    w = max(len(r) for r in rows)
    return [r.ljust(w, ".") for r in rows]


def render(rows, scale):
    h, w = len(rows), len(rows[0])
    img = Image.new("RGBA", (w * scale, h * scale), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    for y, r in enumerate(rows):
        for x, ch in enumerate(r):
            if ch in PAL:
                d.rectangle([x * scale, y * scale, (x + 1) * scale - 1, (y + 1) * scale - 1], fill=PAL[ch] + (255,))
    return img


def sheet(out):
    frames = [("sit", SIT), ("blink", BLINK), ("walk 1", WALK1), ("walk 2", WALK2), ("sleep", SLEEP)]
    big, small = 12, 3
    pad = 36
    imgs = [(n, render(grid(f), big), render(grid(f), small)) for n, f in frames]
    W = sum(i[1].width for i in imgs) + pad * (len(imgs) + 1)
    H = imgs[0][1].height + 190
    bg = Image.new("RGBA", (W, H), (233, 236, 240, 255))
    d = ImageDraw.Draw(bg)
    font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 26)
    sm = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 18)
    d.text((pad, 14), "Luna — pixel style (original sprite)", fill=(40, 40, 46), font=font)
    x = pad
    for name, im, actual in imgs:
        bg.alpha_composite(im, (x, 60))
        d.text((x, 60 + im.height + 10), name, fill=(60, 60, 66), font=sm)
        d.text((x, 60 + im.height + 40), "on screen:", fill=(110, 110, 118), font=sm)
        bg.alpha_composite(actual, (x + 110, 60 + im.height + 34))
        x += im.width + pad
    bg.save(out)


if __name__ == "__main__":
    sheet(sys.argv[1] if len(sys.argv) > 1 else "luna.png")
