"""Writes Skills.icon/icon.json: one look for light and dark alike."""
import json, pathlib


def gray(v):
    return f"extended-gray:{v:.5f},1.00000"


def gradient(a, b, start=(0.5, 0.0), stop=(0.5, 1.0)):
    return {
        "linear-gradient": [a, b],
        "orientation": {
            "start": {"x": start[0], "y": start[1]},
            "stop": {"x": stop[0], "y": stop[1]},
        },
    }


# The key's skirt (the icon background) and its face, lit from above.
SKIRT = gradient(gray(0.13), gray(0.01))
FACE = gradient(gray(0.20), gray(0.09))
# The slash: white at the top, settling into a soft silver along its lean.
SLASH = gradient(gray(1.00), gray(0.72), (0.6, 0.0), (0.4, 1.0))


def group(name, image, fill, translucency=None, shadow=0.5):
    return {
        "name": name,
        "layers": [{"name": name, "image-name": image, "glass": True, "fill": fill}],
        "lighting": "combined",
        "specular": True,
        "shadow": {"kind": "neutral", "opacity": shadow},
        "translucency": {"enabled": translucency is not None, "value": translucency or 0.5},
    }


icon = {
    "color-space-for-untagged-svg-colors": "display-p3",
    "fill": SKIRT,
    # First group draws on top.
    "groups": [
        group("Slash", "Slash.svg", SLASH, shadow=0.4),
        group("Face", "Key Face.svg", FACE, translucency=0.05, shadow=0.6),
    ],
    "supported-platforms": {"squares": ["macOS"]},
}

path = pathlib.Path(__file__).with_name("Skills.icon") / "icon.json"
path.write_text(json.dumps(icon, indent=2) + "\n")
print("wrote", path)
