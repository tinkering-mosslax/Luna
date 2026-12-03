"""Luna, a tiny pixel-art black cat with blue eyes (original sprite).

Built on an 18x15 grid in the classic "tiny pixel cat" style: an oversized
square head (11 wide), 1x2 slit eyes, one-pixel nose, a compact sitting body,
and a one-row tail lying along the ground with its tip lifted.
Run:  python3 tools/luna_sprite.py            (exports frames, icons and the Rust table)
      python3 tools/luna_sprite.py preview.png (draws a preview sheet)
"""
import sys
from PIL import Image, ImageDraw, ImageFont

# The frames are drawn with these "tabby" letters, then recoloured by to_black().
PAL = {
    "O": (43, 30, 24),      # outline, eyes, nose
    "S": (88, 62, 42),      # tabby stripes
    "b": (122, 90, 62),     # shade
    "B": (156, 118, 80),    # fur
    "C": (199, 164, 122),   # light fur (cheeks, inner ear, tail tip)
    "W": (236, 224, 204),   # muzzle, chest, paws
}

# Sitting (the main pose).
SIT = [
    "...........O....O..",
    "..........OCO..OCO.",
    ".........OBCOOOBCO.",
    ".........OBBSBSBBO.",
    "........OBBBSBSBBBO",
    "........OBBBBBBBBBO",
    "........OBBBOBBBOBO",
    "........OCBBOBBBOCO",
    ".........ObBBCOCBbO",
    ".......OObSBBBCBBO.",
    "OO....OBSBSbbbbbO..",
    "OCOOOOOCBObbbbbbO..",
    ".OCSBSBSbbOOOCOCO..",
    "..OOOOObbCCCOCOCO..",
    ".......OOOOOOOOOO..",
]


def blink(rows):
    """Close the eyes: drop the top eye pixel, keep a one-pixel line."""
    out = list(rows)
    out[6] = out[6][:12] + "B" + out[6][13:16] + "B" + out[6][17:]
    return out


# Walking: same head, body lifted onto four legs, tail raised behind.
_HEAD = SIT[:9]
WALK1 = _HEAD + [
    ".OO....OObSBBBCBBO.",
    "OCO...OBSBSbbbbbO..",
    ".OBOOOBBBbbbbbbbO..",
    "..OOObbbbbbbbbbbO..",
    "....OCO.OCO.OCO.OCO",
    "....OOO.OOO.OOO.OOO",
]
WALK2 = _HEAD + [
    ".OO....OObSBBBCBBO.",
    "OCO...OBSBSbbbbbO..",
    ".OBOOOBBBbbbbbbbO..",
    "..OOObbbbbbbbbbbO..",
    "......OCOCO..OCOCO.",
    "......OOOOO..OOOOO.",
]

# Sleeping: eyes shut, head lowered onto the paws.
SLEEP = ["." * 19] + blink(SIT)[:8] + [
    ".........ObBBCOCBbO",
    ".......OObSBBBCBBO.",
    "OO....OBSBSbbbbbO..",
    "OCOOOOOCBObbbbbbO..",
    ".OCSBSBSbbOOOOOOO..",
    "..OOOOOOOO.........",
]
SLEEP[7] = SLEEP[7][:12] + "B" + SLEEP[7][13:16] + "B" + SLEEP[7][17:]


# Swatting (something's due and you haven't done it): ears laid back, eyes wide open, and
# a front paw raised and struck out at chin height. The two frames alternate quickly.
def angry(rows):
    out = list(rows)
    out[0] = "..................."
    out[1] = ".........OO.....OO."
    out[2] = ".........OBOOOOOBO."
    return out


SWAT_WIND = angry(SIT[:9]) + SIT[9:]
SWAT_STRIKE = angry(SIT[:8]) + [
    ".........ObBBCOOOOO",
    ".......OObSBBBCOWWO",
    "OO....OBSBSbbbbOWWO",
    "OCOOOOOCBObbbbbbOOO",
    ".OCSBSBSbbOOOCOO...",
    "..OOOOObbCCCOCO....",
    ".......OOOOOOOO....",
]


# Held up by the scruff (dragged about): hanging below her head, legs dangling and tail down,
# ears up and eyes open, calm about it. Swinging, her legs and tail trail behind the way
# she's moved (moved right, they trail left).
_HANGING = SIT[:9]
SCRUFF = _HANGING + [
    "...........ObBbO...",
    "..........OBBWBBO..",
    "..........ObBWBbO..",
    "........OOOBBBBBO..",
    "........OSOCO.OCO..",
    ".........OOOO.OO...",
]
SCRUFF_TRAIL_LEFT = _HANGING + [
    "...........ObBbO...",
    "..........OBBWBBO..",
    ".........ObBWBbO...",
    ".......OOOBBBBBO...",
    ".......OSOCO.OCO...",
    "........OOOO.OO....",
]
SCRUFF_TRAIL_RIGHT = _HANGING + [
    "...........ObBbO...",
    "..........OBBWBBO..",
    "...........ObBWBbO.",
    ".........OOOBBBBBO.",
    ".........OSOCO.OCO.",
    "..........OOOO.OO..",
]


# Working on a reply: she sits at a laptop in front of her and types. Her front legs reach
# forward onto its keys (the laptop itself is a separate prop, LAPTOP, drawn behind her so
# her paws are over the keys). REACH: both paws resting on the keys; TYPE: one paw lifted,
# then the other.
_FRONT = SIT[:9]
REACH = _FRONT + [
    ".......OObSBBBCBBO.",
    "OO....OBSBSbbbbbO..",
    "OCOOOOOCBObbbOWOOWO",
    ".OCSBSBSbbOOOOWOOWO",
    "..OOOOObbCCCOOOOWOW",
    ".......OOOOOOOOOO..",
]
# Lift the closed laptop against her chest, then sweep it down and flip the lid.
TUCK = _FRONT + [
    ".O.....OObSBBBCBBO.",
    "OCO...OBSBSbbbOWOO.",
    "OBOOOOOCBObbbbbOO..",
    ".OCSBSBSbbOOOCOO...",
    "..OOOOObbCCCOCOCO..",
    ".......OOOOOOOOOO..",
]
FLIP = ["..................."] + _FRONT + [
    "OO....OBSBSbbbObOWO",
    "OCOOOOOCBObbbbbOOO.",
    ".OCSBSBSbbOOOCOCO..",
    "..OOOOObbCCCOCO.OOO",
    ".......OOOOOOOOOO..",
]
# Keep the two gray foreleg lines from SIT readable at desktop size. The near paw is
# left of the far paw in this right-facing grid. The wrist that lifts bends forward.
TYPE_A = _FRONT + [
    ".......OObSBBBCBBO.",
    ".O....OBSBSbbbbOWO.",
    "OCOOOOOCBObbbOWOOWO",
    ".OCSBSBSbbOOOOWOOOO",
    "..OOOOObbCCCOOOOW..",
    ".......OOOOOOOOOO..",
]
TYPE_B = _FRONT + [
    ".......OObSBBBCBBO.",
    "OO....OBSBSbbOWOO..",
    "OCOOOOOCBObbbOOWOWO",
    ".OCSBSBSbbOOOOOOOWO",
    "..OOOOObbCCCOOO.OOW",
    ".......OOOOOOOOOO..",
]

# Her laptop, seen from the side: the base on the ground in front of her and the lid tilted
# back, its screen glowing towards her. Frames: closed, half open, open. It's a prop, not
# part of her sprite: LAPTOP_AT is where its top-left sits in her sprite's pixels (facing
# right; it goes past her 19 columns, in front of her).
LAPTOP_AT = (15, 8)
LAPTOP_CLOSED = [
    "...........",
    "...........",
    ".......LL..",
    ".....LLll..",
    "...LLll....",
    ".LLll......",
    ".ll........",
]
LAPTOP_HALF = [
    "...........",
    "...........",
    ".....l.....",
    ".....Ml....",
    "......Ml...",
    ".LLLLLLL...",
    "lllllllll..",
]
LAPTOP_OPEN = [
    ".........Ml",
    ".........Ml",
    "........Ml.",
    "........Ml.",
    "........l..",
    ".LLLLLLLl..",
    "lllllllll..",
]


# ---------------------------------------------------------------- black cat
# Same build, black coat, blue eyes.
BLACK_PAL = {
    "O": (14, 14, 18),      # outline
    "K": (36, 36, 44),      # coat
    "k": (26, 26, 32),      # coat shade
    "H": (66, 66, 80),      # sheen (cheeks, back, tail tip)
    "p": (150, 96, 110),    # inner ear
    "N": (190, 120, 132),   # nose
    "E": (96, 176, 246),    # blue eye
    "Y": (246, 206, 72),    # yellow eye
    "L": (184, 188, 200),   # laptop: keys and lid edge
    "l": (120, 124, 140),   # laptop: body
    "M": (150, 206, 252),   # laptop: the screen's glow
}

def to_black(rows, eyes=True):
    """Recolour a tabby frame: coat black, no stripes, sheen where the fur was light."""
    out = []
    for y, r in enumerate(grid(rows)):
        row = []
        for x, ch in enumerate(r):
            if ch == "C":
                ch = "p" if y <= 2 else "H"      # ears: pink inside; elsewhere: sheen
            elif ch in "BS":
                ch = "K"
            elif ch == "b":
                ch = "k"
            elif ch == "W":
                ch = "H"
            row.append(ch)
        out.append(row)
    # Face features sit at fixed columns: eyes at x=12 and x=16, nose at x=14.
    for y, row in enumerate(out):
        if not 5 <= y <= 9:
            continue
        for x in (12, 14, 16):
            if row[x] == "O" and row[x - 1] not in ".O" and row[x + 1] not in ".O":
                if x == 14:
                    row[x] = "N"
                elif eyes:
                    row[x] = "E"
                else:
                    row[x] = "H"   # closed eye: a soft charcoal line
    return ["".join(r) for r in out]


def grid(rows):
    w = max(len(r) for r in rows)
    return [r.ljust(w, ".") for r in rows]


def render(rows, scale, pal=None):
    pal = pal or PAL
    rows = grid(rows)
    h, w = len(rows), len(rows[0])
    img = Image.new("RGBA", (w * scale, h * scale), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    for y, r in enumerate(rows):
        for x, ch in enumerate(r):
            if ch in pal:
                d.rectangle([x * scale, y * scale, (x + 1) * scale - 1, (y + 1) * scale - 1], fill=pal[ch] + (255,))
    return img


FRAMES = [("sit", SIT), ("blink", blink(SIT)), ("walk 1", WALK1), ("walk 2", WALK2), ("sleep", SLEEP), ("swat 1", SWAT_WIND), ("swat 2", SWAT_STRIKE), ("held", SCRUFF), ("reach", REACH), ("type 1", TYPE_A), ("type 2", TYPE_B)]


def sheet(out):
    big = 14
    pad = 30
    imgs = [(n, render(f, big), render(f, 4)) for n, f in FRAMES]
    top = max(i[1].height for i in imgs)
    W = sum(i[1].width for i in imgs) + pad * (len(imgs) + 1)
    H = top + 150
    bg = Image.new("RGBA", (W, H), (255, 255, 255, 255))
    d = ImageDraw.Draw(bg)
    f = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 16)
    x = pad
    for n, im, small in imgs:
        bg.alpha_composite(im, (x, 20 + top - im.height))
        d.text((x, top + 30), n, fill=(90, 90, 90), font=f)
        bg.alpha_composite(small, (x, H - 20 - small.height))
        x += im.width + pad
    bg.save(out)


# ---------------------------------------------------------------- export
def ear_twitch(rows):
    """Left ear folds down for a moment."""
    out = list(rows)
    out[0] = "................O.."
    out[1] = ".........OOCO..OCO."
    return out


def luna_frames():
    return {
        "SIT": [to_black(SIT)],
        "BLINK": [to_black(blink(SIT), eyes=False)],
        "EAR": [to_black(ear_twitch(SIT))],
        "WALK": [to_black(WALK1), to_black(WALK2)],
        "SLEEP": [to_black(SLEEP, eyes=False)],
        "HELD": [to_black(SCRUFF), to_black(SCRUFF_TRAIL_LEFT), to_black(SCRUFF_TRAIL_RIGHT)],
        "SWAT": [to_black(SWAT_WIND), to_black(SWAT_STRIKE)],
        "REACH": [to_black(REACH), to_black(TUCK), to_black(FLIP)],
        "TYPE": [to_black(TYPE_A), to_black(TYPE_B)],
    }


# Props: drawn beside her, not recoloured; (frames, where they sit in her sprite's pixels).
def prop_frames():
    return {
        "LAPTOP": ([LAPTOP_CLOSED, LAPTOP_HALF, LAPTOP_OPEN], LAPTOP_AT),
    }


def export(root):
    import os
    sprites = os.path.join(root, "src-tauri", "sprites")
    os.makedirs(sprites, exist_ok=True)
    for f in os.listdir(sprites):
        os.remove(os.path.join(sprites, f))
    rs = ["#![cfg_attr(not(windows), allow(dead_code))]",
          "// Generated by tools/luna_sprite.py — do not edit.",
          "// Frames are 1x pixel art; the cat window scales them up by a whole number.",
          "",
          "pub struct Anim {",
          "    pub frames: &'static [&'static [u8]],",
          "}",
          ""]
    props = prop_frames()
    for name, frames in list(luna_frames().items()) + [(n, f) for n, (f, _) in props.items()]:
        files = []
        for i, f in enumerate(frames):
            fn = f"{name.lower()}_{i}.png"
            render(f, 1, BLACK_PAL).save(os.path.join(sprites, fn), optimize=True)
            files.append(fn)
        rs.append(f"pub const {name}: Anim = Anim {{")
        rs.append("    frames: &[")
        rs += [f'        include_bytes!("../sprites/{fn}"),' for fn in files]
        rs.append("    ],")
        rs.append("};")
        rs.append("")
        if name in props:
            x, y = props[name][1]
            rs.append(f"/// Where {name} sits: its top-left in her sprite's pixels (facing right).")
            rs.append(f"pub const {name}_AT: (i32, i32) = ({x}, {y});")
            rs.append("")
    with open(os.path.join(root, "src-tauri", "src", "sprites.rs"), "w") as fh:
        fh.write("\n".join(rs))
    # her face, for the app icons
    face = [r[8:19] for r in grid(to_black(SIT))[:9]]
    icons = os.path.join(root, "src-tauri", "icons")
    def icon(size):
        n = max(1, size // 11)
        im = render(face, n, BLACK_PAL)
        canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        canvas.alpha_composite(im, ((size - im.width) // 2, (size - im.height) // 2))
        return canvas
    icon(512).save(os.path.join(icons, "icon.png"))
    icon(32).save(os.path.join(icons, "32x32.png"))
    icon(128).save(os.path.join(icons, "128x128.png"))
    icon(256).save(os.path.join(icons, "128x128@2x.png"))
    big = icon(256)
    big.save(os.path.join(icons, "icon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
             append_images=[icon(sz) for sz in (16, 24, 32, 48, 64, 128)])
    print("exported", sum(len(v) for v in luna_frames().values()) + sum(len(f) for f, _ in prop_frames().values()), "frames")


if __name__ == "__main__":
    import os
    if len(sys.argv) > 1:
        sheet(sys.argv[1])
    else:
        export(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
