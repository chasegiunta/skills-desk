"""Writes the layer SVGs in Skills.icon/Assets (1024x1024 canvas).

The whole icon is one black keycap: the icon's own background is the key's
skirt, the face is a slightly raised square inside it, and a white slash sits
on the face, the key that invokes a skill.
"""
import pathlib

ASSETS = pathlib.Path(__file__).with_name("Skills.icon") / "Assets"

# The face sits toward the top of the tile, so more skirt shows below it,
# as on a real key seen from slightly above.
FACE = dict(x=104, y=78, w=816, h=800, r=190)
SLASH_TOP = (632, 228)
SLASH_BOTTOM = (392, 728)
SLASH_WIDTH = 112


def svg(body):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" '
        f'viewBox="0 0 1024 1024">{body}</svg>\n'
    )


def write(name, body):
    (ASSETS / name).write_text(svg(body))


for old in ASSETS.glob("*"):
    old.unlink()
f = FACE
write(
    "Key Face.svg",
    f'<rect x="{f["x"]}" y="{f["y"]}" width="{f["w"]}" height="{f["h"]}" '
    f'rx="{f["r"]}" fill="#FFFFFF"/>',
)
(x1, y1), (x2, y2) = SLASH_TOP, SLASH_BOTTOM
write(
    "Slash.svg",
    f'<path d="M{x1} {y1} L{x2} {y2}" stroke="#FFFFFF" '
    f'stroke-width="{SLASH_WIDTH}" stroke-linecap="round"/>',
)
print("\n".join(sorted(p.name for p in ASSETS.glob("*.svg"))))
